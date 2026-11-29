package app.pocketlibrary

import android.app.Activity
import android.content.ComponentName
import android.content.Intent
import android.net.Uri
import android.os.Bundle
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
class PlaybackArgs {
  var bookId: Long = 0
  var uri: String? = null
  var title: String = ""
  var author: String = ""
  var artworkPath: String? = null
  var durationMs: Long = 0
  var positionMs: Long = 0
  var speed: Double = 1.0
  var sleepTimerMinutes: Long = 0
}

@InvokeArg
class SeekArgs {
  var positionMs: Long = 0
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

    val current = AudioService.latest
    val resuming = current.bookId == args.bookId &&
      current.status != "idle" &&
      current.status != "ended"
    if (!resuming && args.uri.isNullOrBlank()) {
      invoke.reject("The narration could not be found.", "no_narration")
      return
    }

    withController(invoke) { media ->
      val speed = args.speed.toFloat().coerceIn(0.5f, 3f)
      media.setPlaybackSpeed(speed)
      AudioService.latest = AudioService.latest.copy(speed = speed.toDouble())
      if (resuming) {
        if (args.positionMs > 0) media.seekTo(args.positionMs)
        media.play()
        publish(media, args.durationMs)
      } else {
        if (args.sleepTimerMinutes > 0) {
          armSleepTimer(media, args.sleepTimerMinutes)
        }
        val uri = args.uri ?: ""
        val item = MediaItem.Builder()
          .setMediaId(args.bookId.toString())
          .setUri(uri)
          .setMediaMetadata(
            MediaMetadata.Builder()
              .setTitle(args.title)
              .setArtist(args.author)
              .setDurationMs(args.durationMs)
              .apply {
                args.artworkPath?.let { setArtworkUri(Uri.fromFile(File(it))) }
              }
              .build(),
          )
          .build()
        media.setMediaItem(item)
        if (args.positionMs > 0) media.seekTo(args.positionMs)
        media.prepare()
        media.play()
        publish(media, args.durationMs)
      }
      AudioService.latest.toJSObject()
    }
  }

  @Command
  fun pause(invoke: Invoke) {
    withController(invoke) { media ->
      media.pause()
      publish(media, 0)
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
      media.seekTo(args.positionMs.coerceAtLeast(0))
      publish(media, 0)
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
    invoke.resolve(AudioService.latest.toJSObject())
  }

  @Command
  fun stop(invoke: Invoke) {
    controller?.let { media ->
      media.stop()
      media.clearMediaItems()
    }
    AudioService.latest = PlaybackSnapshot.idle()
    activity.stopService(Intent(activity, AudioService::class.java))
    invoke.resolve(AudioService.latest.toJSObject())
  }

  override fun onDestroy(activity: AppCompatActivity) {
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

  private fun publish(media: MediaController, fallbackDurationMs: Long) {
    AudioService.latest = snapshotOf(media, fallbackDurationMs)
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
      fallbackDurationMs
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
    )
  }
}
