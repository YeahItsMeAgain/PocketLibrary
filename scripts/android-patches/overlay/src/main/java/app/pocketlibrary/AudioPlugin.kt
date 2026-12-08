package app.pocketlibrary

import android.app.Activity
import android.content.ComponentName
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.view.WindowManager
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionToken
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File

@InvokeArg
class PlayItemArg {
  var title: String = ""
  var uri: String = ""
  var durationMs: Long = 0
}

@InvokeArg
class PlaybackArgs {
  var bookId: Long = 0
  /** One entry per file of the narration, in listening order. */
  var items: List<PlayItemArg> = emptyList()
  var title: String = ""
  var author: String = ""
  var artworkPath: String? = null
  var itemIndex: Int = 0
  var positionMs: Long = 0
  var speed: Double = 1.0
  var sleepTimerMinutes: Long = 0
}

@InvokeArg
class KeepScreenArg {
  var on: Boolean = false
}

@InvokeArg
class SeekArgs {
  var positionMs: Long = 0
  /** The playlist item to seek inside; -1 seeks within the current item. */
  var itemIndex: Int = -1
}

@InvokeArg
class CorrectedTocArg {
  var offset: Long = 0
  var magicOffset: Long = -1
  var toc: List<Int> = emptyList()
  var bookId: Long = 0
  var uri: String = ""
}

@InvokeArg
class SpeedArgs {
  var speed: Double = 1.0
}

@InvokeArg
class SleepArgs {
  var minutes: Long = 0
}

/**
 * The command side of the playback seam (ADR 0008).
 *
 * Commands are request/response only; the service reports position back to
 * Rust by JNI. A `MediaController` binds this activity to the singleton
 * `AudioService` and forwards play, pause, seek and stop to it.
 */
@TauriPlugin
class AudioPlugin(private val activity: Activity) : Plugin(activity) {
  private var controller: MediaController? = null

  @Command
  fun play(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(PlaybackArgs::class.java)
    } catch (error: Exception) {
      invoke.reject("The playback request is invalid.", "invalid_request")
      return
    }

    // A patch measured for another Book must not survive into this Book's
    // streams: book switches reach play() without passing through stop().
    AudioService.tocPatch?.let { patch ->
      if (patch.bookId != args.bookId) AudioService.tocPatch = null
    }

    val current = AudioService.latest
    val resuming = current.bookId == args.bookId &&
      current.status != "idle" &&
      current.status != "ended"
    if (!resuming && args.items.isEmpty()) {
      invoke.reject("The narration could not be found.", "no_narration")
      return
    }

    withController(invoke) { media ->
      val speed = args.speed.toFloat().coerceIn(0.5f, 3f)
      media.setPlaybackSpeed(speed)
      AudioService.latest = AudioService.latest.copy(speed = speed.toDouble())
      if (resuming) {
        seekInto(media, args.itemIndex, args.positionMs)
        media.play()
        publish(media)
      } else {
        if (args.sleepTimerMinutes > 0) {
          armSleepTimer(media, args.sleepTimerMinutes)
        }
        // The whole narration is one playlist. Every item carries the Book's
        // metadata, so the notification and lock screen never show a file name.
        val items = args.items.map { chapter ->
          MediaItem.Builder()
            .setMediaId(args.bookId.toString())
            .setUri(chapter.uri)
            .setMediaMetadata(
              MediaMetadata.Builder()
                .setTitle(args.title)
                .setArtist(args.author)
                .setSubtitle(chapterLabel(chapter.title))
                .setDurationMs(chapter.durationMs)
                .apply {
                  args.artworkPath?.let { setArtworkUri(Uri.fromFile(File(it))) }
                }
                .build(),
            )
            .build()
        }
        media.setMediaItems(items)
        seekInto(media, args.itemIndex, args.positionMs)
        media.prepare()
        media.play()
        publish(media)
      }
      AudioService.latest.toJSObject()
    }
  }

  @Command
  fun pause(invoke: Invoke) {
    withController(invoke) { media ->
      media.pause()
      publish(media)
      AudioService.latest.toJSObject()
    }
  }

  @Command
  fun seek(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(SeekArgs::class.java)
    } catch (error: Exception) {
      invoke.reject("The seek position is invalid.", "invalid_request")
      return
    }
    withController(invoke) { media ->
      seekInto(media, args.itemIndex, args.positionMs)
      publish(media)
      AudioService.latest.toJSObject()
    }
  }

  @Command
  fun setSpeed(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(SpeedArgs::class.java)
    } catch (error: Exception) {
      invoke.reject("The playback speed is invalid.", "invalid_request")
      return
    }
    withController(invoke) { media ->
      val speed = args.speed.toFloat().coerceIn(0.5f, 3f)
      media.setPlaybackSpeed(speed)
      AudioService.latest = AudioService.latest.copy(speed = speed.toDouble())
      AudioService.latest.toJSObject()
    }
  }

  @Command
  fun sleepTimer(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(SleepArgs::class.java)
    } catch (error: Exception) {
      invoke.reject("The sleep timer is invalid.", "invalid_request")
      return
    }
    withController(invoke) { media ->
      armSleepTimer(media, args.minutes)
      AudioService.latest.toJSObject()
    }
  }

  @Command
  fun state(invoke: Invoke) {
    // Report the player's position now, not the last tick's. `latest` is only
    // refreshed once a second, so serving it here meant the WebView could never
    // learn where the voice was between ticks, and Follow could only be as
    // current as that cache. A MediaController reads its position locally
    // (ExoPlayer answers from its own clock), so this is cheap and it is the
    // honest number.
    val live = controller?.let { media ->
      snapshotOf(media, AudioService.latest.durationMs).also { AudioService.latest = it }
    }
    invoke.resolve((live ?: AudioService.latest).toJSObject())
  }

  /**
   * Register the corrected Xing TOC the Rust shell measured for the Book
   * about to play.
   *
   * The service's data source splices these 100 bytes into reads overlapping
   * the TOC range, erases the Xing magic and reports an unknown length, so
   * the extractor falls back to its frame-accurate index seeker. The shell
   * sends this before the play command; a patch registered after the
   * extractor opened the stream would never be read. No patch (the
   * default) is a pass-through.
   */
  @Command
  fun setCorrectedToc(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(CorrectedTocArg::class.java)
    } catch (error: Exception) {
      invoke.reject("The corrected TOC is invalid.", "invalid_request")
      return
    }
    AudioService.tocPatch = TocPatch(
      args.offset,
      ByteArray(args.toc.size) { args.toc[it].toByte() },
      args.magicOffset,
      args.bookId,
      args.uri,
    )
    invoke.resolve(JSObject().put("patched", true).put("entries", args.toc.size))
  }

  @Command
  fun clearCorrectedToc(invoke: Invoke) {
    AudioService.tocPatch = null
    invoke.resolve(JSObject().put("patched", false))
  }

  @Command
  fun stop(invoke: Invoke) {
    AudioService.tocPatch = null
    controller?.let { media ->
      media.stop()
      media.clearMediaItems()
    }
    AudioService.latest = PlaybackSnapshot.idle()
    activity.stopService(Intent(activity, AudioService::class.java))
    invoke.resolve(AudioService.latest.toJSObject())
  }

  /**
   * Keep the window awake while a narration is being followed.
   *
   * The media service already keeps *playback* alive with the screen off, but
   * the listener is reading a page that Follow moves, and Android dims and
   * locks the screen under them mid-sentence. `FLAG_KEEP_SCREEN_ON` is scoped
   * to this window: it is released when the app leaves the foreground and when
   * the page clears it, so it cannot hold a powered display behind the
   * listener's back (unlike a `PARTIAL_WAKE_LOCK`, which would).
   */
  @Command
  fun keepScreenOn(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(KeepScreenArg::class.java)
    } catch (error: Exception) {
      invoke.reject("The keep-screen request is invalid.", "invalid_request")
      return
    }
    activity.runOnUiThread {
      if (args.on) {
        activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
      } else {
        activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
      }
      invoke.resolve(JSObject().put("on", args.on))
    }
  }

  override fun onDestroy(activity: AppCompatActivity) {
    activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    controller?.release()
    controller = null
  }

  private fun withController(invoke: Invoke, block: (MediaController) -> JSObject) {
    val existing = controller
    if (existing != null && existing.isConnected) {
      invoke.resolve(block(existing))
      return
    }

    val token = SessionToken(activity, ComponentName(activity, AudioService::class.java))
    val future = MediaController.Builder(activity, token).buildAsync()
    future.addListener({
      try {
        val media = future.get()
        controller = media
        media.addListener(object : Player.Listener {
          override fun onPlayerError(error: PlaybackException) {
            AudioService.latest = snapshotOf(media, 0)
          }
        })
        invoke.resolve(block(media))
      } catch (error: Exception) {
        invoke.reject(
          error.message ?: "The Android player could not start.",
          "playback_failed",
        )
      }
    }, ContextCompat.getMainExecutor(activity))
  }

  /**
   * Send the timer to the service, which owns the countdown, and mirror the
   * chosen length so the command answers before the next JNI tick.
   */
  private fun armSleepTimer(media: MediaController, minutes: Long) {
    val valid = minutes in 1..720
    media.sendCustomCommand(
      SessionCommand(
        "app.pocketlibrary.action.SET_SLEEP",
        Bundle.EMPTY,
      ),
      Bundle().apply { putLong("minutes", if (valid) minutes else 0) },
    )
    AudioService.latest = AudioService.latest.copy(
      sleepTimerMinutes = if (valid) minutes else null,
      sleepTimerRemainingMs = if (valid) minutes * 60_000 else null,
    )
  }

  /**
   * A chapter's display label without its folder or extension.
   *
   * A landed set stores the relative torrent path as the chapter title, which
   * is a file name; the notification is the Book's, so only the last segment
   * and its stem may appear here.
   */
  private fun chapterLabel(title: String): CharSequence? {
    val name = title.substringAfterLast('/').substringAfterLast('\\').trim()
    if (name.isEmpty()) return null
    val label = name.substringBeforeLast('.', name).trim()
    return label.ifEmpty { null }
  }

  /** Move to one position on the Book's timeline, already resolved to a file. */
  private fun seekInto(media: MediaController, itemIndex: Int, positionMs: Long) {
    val position = positionMs.coerceAtLeast(0)
    val lastIndex = (media.mediaItemCount - 1).coerceAtLeast(0)
    if (media.mediaItemCount > 0 && itemIndex in 0..lastIndex) {
      media.seekTo(itemIndex, position)
    } else {
      media.seekTo(position)
    }
  }

  private fun publish(media: MediaController) {
    AudioService.latest = snapshotOf(media, 0)
  }

  private fun snapshotOf(media: MediaController, fallbackDurationMs: Long): PlaybackSnapshot {
    val status = when {
      media.playerError != null -> "error"
      media.playbackState == Player.STATE_ENDED -> "ended"
      media.playbackState == Player.STATE_BUFFERING -> "buffering"
      media.playbackState == Player.STATE_READY ->
        if (media.playWhenReady) "playing" else "paused"
      media.currentMediaItem == null -> "idle"
      else -> "paused"
    }
    val duration = if (media.duration != C.TIME_UNSET && media.duration > 0) {
      media.duration
    } else {
      media.currentMediaItem?.mediaMetadata?.durationMs ?: fallbackDurationMs
    }
    return PlaybackSnapshot(
      bookId = media.currentMediaItem?.mediaId?.toLongOrNull(),
      status = status,
      positionMs = media.currentPosition.coerceAtLeast(0),
      durationMs = duration,
      error = media.playerError?.message,
      speed = AudioService.latest.speed,
      sleepTimerMinutes = AudioService.latest.sleepTimerMinutes,
      sleepTimerRemainingMs = AudioService.latest.sleepTimerRemainingMs,
      itemIndex = if (media.mediaItemCount > 0) media.currentMediaItemIndex else 0,
    )
  }
}
