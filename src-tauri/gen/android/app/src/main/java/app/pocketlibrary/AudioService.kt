package app.pocketlibrary

import android.app.PendingIntent
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.extractor.DefaultExtractorsFactory
import androidx.media3.extractor.Extractor
import androidx.media3.extractor.ExtractorsFactory
import androidx.media3.extractor.mp3.Mp3Extractor
import androidx.media3.session.CommandButton
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionResult
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture

/**
 * The player that keeps a narration alive with the screen off (ADR 0008).
 *
 * Media3's `MediaSessionService` owns the `ExoPlayer`, posts the media
 * notification and serves the lock-screen and media-button controls. It is a
 * foreground service of type `mediaPlayback`, declared in the Android manifest
 * overlay. Audio focus is handled by `ExoPlayer` itself: a transient loss
 * pauses and a gain resumes.
 *
 * The service owns the listening position and reports it to Rust once a second
 * by JNI rather than waiting for the page, which Android may suspend.
 */
@androidx.annotation.OptIn(UnstableApi::class)
class AudioService : MediaSessionService() {
  companion object {
    private const val ACTION_SKIP_BACK = "app.pocketlibrary.action.SKIP_BACK"
    private const val ACTION_SKIP_FORWARD = "app.pocketlibrary.action.SKIP_FORWARD"
    private const val ACTION_SET_SPEED = "app.pocketlibrary.action.SET_SPEED"
    private const val ACTION_SET_SLEEP = "app.pocketlibrary.action.SET_SLEEP"
    private const val SKIP_MS = 30_000L
    private const val TICK_MS = 1_000L
    private const val MIN_SPEED = 0.5f
    private const val MAX_SPEED = 3.0f
    private const val MAX_SLEEP_MINUTES = 720L

    /** The most recent report, readable by the plugin without binding again. */
    @Volatile
    internal var latest: PlaybackSnapshot = PlaybackSnapshot.idle()

    /**
     * A corrected Xing TOC registered by the Rust shell for the Book about
     * to play, spliced into reads by [TocPatchDataSource]. Null (the
     * default, and the state after every stop) means the data source is a
     * pure pass-through: files the shell's walk refuses play exactly as
     * before. The shell registers before the play command, because the
     * extractor snapshots its seeker when it opens the stream.
     */
    @Volatile
    internal var tocPatch: TocPatch? = null
  }

  private var player: ExoPlayer? = null
  private var session: MediaSession? = null
  private var currentBookId: Long? = null
  private var speed = 1.0f
  private var sleepTimerMinutes: Long? = null
  private var sleepDeadlineMs: Long? = null
  private val handler = Handler(Looper.getMainLooper())
  private val ticker = object : Runnable {
    override fun run() {
      publish()
      handler.postDelayed(this, TICK_MS)
    }
  }
  private val sleepExpiry = object : Runnable {
    override fun run() {
      sleepTimerMinutes = null
      sleepDeadlineMs = null
      player?.pause()
      publish()
    }
  }

  override fun onCreate() {
    super.onCreate()

    val exo = ExoPlayer.Builder(this)
      .setMediaSourceFactory(
        DefaultMediaSourceFactory(
          TocPatchFactory(DefaultDataSource.Factory(this)),
          IndexSeekingExtractorsFactory,
        ),
      )
      .setAudioAttributes(
        AudioAttributes.Builder()
          .setUsage(C.USAGE_MEDIA)
          .setContentType(C.AUDIO_CONTENT_TYPE_SPEECH)
          .build(),
        /* handleAudioFocus = */ true,
      )
      .setHandleAudioBecomingNoisy(true)
      .setWakeMode(C.WAKE_MODE_LOCAL)
      .build()

    exo.addListener(object : Player.Listener {
      override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
        currentBookId = mediaItem?.mediaId?.toLongOrNull()
        publish()
      }

      override fun onPlaybackStateChanged(playbackState: Int) {
        syncTicker()
      }

      override fun onIsPlayingChanged(isPlaying: Boolean) {
        syncTicker()
      }

      override fun onPlayerError(error: PlaybackException) {
        publish()
      }
    })

    player = exo
    session = buildSession(exo).also { mediaSession ->
      mediaSession.setMediaButtonPreferences(listOf(skipBackButton(), skipForwardButton()))
    }
    latest = PlaybackSnapshot.idle()
  }

  override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? =
    session

  override fun onTaskRemoved(rootIntent: Intent?) {
    val exo = player
    if (exo == null || !exo.playWhenReady || exo.playbackState == Player.STATE_ENDED) {
      stopSelf()
    } else {
      // Listening continues while the task is gone; only Force stop ends it.
      super.onTaskRemoved(rootIntent)
    }
  }

  override fun onDestroy() {
    handler.removeCallbacks(ticker)
    handler.removeCallbacks(sleepExpiry)
    session?.release()
    session = null
    player?.release()
    player = null
    currentBookId = null
    latest = PlaybackSnapshot.idle()
    AudioBridge.publish(latest)
    super.onDestroy()
  }

  private fun buildSession(exo: ExoPlayer): MediaSession {
    val launch = Intent(this, MainActivity::class.java).apply {
      flags = Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP
    }
    val sessionActivity = PendingIntent.getActivity(
      this,
      0,
      launch,
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
    return MediaSession.Builder(this, exo)
      .setSessionActivity(sessionActivity)
      .setCallback(object : MediaSession.Callback {
        override fun onConnectAsync(
          session: MediaSession,
          controller: MediaSession.ControllerInfo,
        ): ListenableFuture<MediaSession.ConnectionResult> {
          val commands = MediaSession.ConnectionResult.DEFAULT_SESSION_COMMANDS
            .buildUpon()
            .add(SessionCommand(ACTION_SKIP_BACK, Bundle.EMPTY))
            .add(SessionCommand(ACTION_SKIP_FORWARD, Bundle.EMPTY))
            .add(SessionCommand(ACTION_SET_SPEED, Bundle.EMPTY))
            .add(SessionCommand(ACTION_SET_SLEEP, Bundle.EMPTY))
            .build()
          return Futures.immediateFuture(
            MediaSession.ConnectionResult.AcceptedResultBuilder(session, controller)
              .setAvailableSessionCommands(commands)
              .build(),
          )
        }

        override fun onCustomCommand(
          session: MediaSession,
          controller: MediaSession.ControllerInfo,
          customCommand: SessionCommand,
          args: Bundle,
        ): ListenableFuture<SessionResult> {
          return when (customCommand.customAction) {
            ACTION_SKIP_BACK -> {
              seekBy(-SKIP_MS)
              Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
            }
            ACTION_SKIP_FORWARD -> {
              seekBy(SKIP_MS)
              Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
            }
            ACTION_SET_SPEED -> {
              setSpeed(args.getDouble("speed", 1.0))
              Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
            }
            ACTION_SET_SLEEP -> {
              armSleepTimer(args.getLong("minutes", 0))
              Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
            }
            else -> Futures.immediateFuture(
              SessionResult(SessionResult.RESULT_ERROR_NOT_SUPPORTED),
            )
          }
        }
      })
      .build()
  }

  /** The notification's back/forward slots skip thirty seconds. */
  private fun skipBackButton(): CommandButton =
    CommandButton.Builder(CommandButton.ICON_SKIP_BACK_30)
      .setSessionCommand(SessionCommand(ACTION_SKIP_BACK, Bundle.EMPTY))
      .setDisplayName("Back 30 seconds")
      .build()

  private fun skipForwardButton(): CommandButton =
    CommandButton.Builder(CommandButton.ICON_SKIP_FORWARD_30)
      .setSessionCommand(SessionCommand(ACTION_SKIP_FORWARD, Bundle.EMPTY))
      .setDisplayName("Forward 30 seconds")
      .build()

  private fun seekBy(deltaMs: Long) {
    val exo = player ?: return
    // A jump crosses file boundaries on the Book's one timeline. Rust owns
    // that arithmetic; Media3's own seek stays inside the current item.
    val target = AudioBridge.skip(exo.currentMediaItemIndex, exo.currentPosition, deltaMs)
    if (target != null) {
      val (index, position) = target
      val lastIndex = (exo.mediaItemCount - 1).coerceAtLeast(0)
      if (exo.mediaItemCount > 0 && index in 0..lastIndex) {
        exo.seekTo(index, position.coerceAtLeast(0))
      }
    } else {
      exo.seekTo((exo.currentPosition + deltaMs).coerceAtLeast(0))
    }
    publish()
  }

  /** The service owns the rate, so a new WebView finds the same one. */
  private fun setSpeed(value: Double) {
    speed = value.toFloat().coerceIn(MIN_SPEED, MAX_SPEED)
    player?.setPlaybackSpeed(speed)
    publish()
  }

  /**
   * The service owns the sleep deadline, not the page.
   *
   * A Handler on the service keeps counting while the WebView is suspended,
   * and pauses the player when it expires. `minutes` <= 0 clears the timer.
   */
  private fun armSleepTimer(minutes: Long) {
    handler.removeCallbacks(sleepExpiry)
    if (minutes <= 0 || minutes > MAX_SLEEP_MINUTES) {
      sleepTimerMinutes = null
      sleepDeadlineMs = null
      publish()
      return
    }
    sleepTimerMinutes = minutes
    val delayMs = minutes * 60_000L
    sleepDeadlineMs = SystemClock.elapsedRealtime() + delayMs
    handler.postDelayed(sleepExpiry, delayMs)
    publish()
  }

  private fun syncTicker() {
    handler.removeCallbacks(ticker)
    val exo = player
    if (exo != null &&
      (exo.isPlaying || exo.playbackState == Player.STATE_BUFFERING)
    ) {
      handler.post(ticker)
    } else {
      publish()
    }
  }

  private fun snapshot(): PlaybackSnapshot {
    val exo = player ?: return PlaybackSnapshot.idle()
    val status = when {
      exo.playerError != null -> "error"
      exo.playbackState == Player.STATE_ENDED -> "ended"
      exo.playbackState == Player.STATE_BUFFERING -> "buffering"
      exo.playbackState == Player.STATE_READY ->
        if (exo.playWhenReady) "playing" else "paused"
      currentBookId == null -> "idle"
      else -> "paused"
    }
    val position = if (currentBookId == null) 0 else exo.currentPosition.coerceAtLeast(0)
    val duration = if (exo.duration != C.TIME_UNSET && exo.duration > 0) {
      exo.duration
    } else {
      exo.currentMediaItem?.mediaMetadata?.durationMs ?: 0L
    }
    return PlaybackSnapshot(
      bookId = currentBookId,
      status = status,
      positionMs = position,
      durationMs = duration,
      error = exo.playerError?.message,
      speed = exo.playbackParameters.speed.toDouble(),
      sleepTimerMinutes = sleepTimerMinutes,
      sleepTimerRemainingMs = sleepDeadlineMs?.let {
        (it - SystemClock.elapsedRealtime()).coerceAtLeast(0)
      },
      itemIndex = if (exo.mediaItemCount > 0) exo.currentMediaItemIndex else 0,
    )
  }

  private fun publish() {
    val next = snapshot()
    latest = next
    AudioBridge.publish(next)
  }
}

/**
 * A corrected Xing table of contents to splice into reads at `offset`, with
 * the Xing magic at `magicOffset` to erase.
 *
 * Erasing the magic is the point: with no Xing header and an unknown stream
 * length (see TocPatchDataSource.open), Mp3Extractor cannot pick the
 * constant-bitrate or Xing seeker and falls back to its index seeker —
 * frame-accurate, built as it reads — instead of interpolating a 100-entry
 * table whose steps are minutes apart on a long file.
 *
 * The patch is bound to one Book and one item URI: it is a process-wide
 * singleton, so without the binding a patch measured for one Book could be
 * spliced into another's streams (unknown length included) after a book
 * switch that never passes through stop. An empty `uri` is the legacy
 * unbound form and matches anything; the Rust shell always sends both.
 */
data class TocPatch(
  val offset: Long,
  val bytes: ByteArray,
  val magicOffset: Long = -1,
  val bookId: Long = 0,
  val uri: String = "",
)

/**
 * Extractors with index seeking enabled for MP3.
 *
 * Index seeking is only *selected* when the chosen seeker is not seekable
 * (Mp3Extractor.computeSeeker), which a registered patch arranges by hiding
 * the Xing magic and the stream length; without a registered patch the
 * length is known and behaviour is exactly as before.
 */
object IndexSeekingExtractorsFactory : ExtractorsFactory {
  override fun createExtractors(): Array<Extractor> =
    DefaultExtractorsFactory().createExtractors().map { extractor ->
      if (extractor is Mp3Extractor) {
        Mp3Extractor(Mp3Extractor.FLAG_ENABLE_INDEX_SEEKING)
      } else {
        extractor
      }
    }.toTypedArray()

  override fun createExtractors(
    uri: Uri,
    httpHeaders: Map<String, List<String>>,
  ): Array<Extractor> = createExtractors()
}

/** Wraps every data source the player opens so [TocPatch] reads are spliced. */
class TocPatchFactory(private val upstream: DataSource.Factory) : DataSource.Factory {
  override fun createDataSource(): DataSource = TocPatchDataSource(upstream.createDataSource())
}

/**
 * A pass-through data source that replaces the bytes of a registered
 * [TocPatch] in flight.
 *
 * The patch is captured at open time, so a registration made before the
 * play command (the Rust shell's ordering) governs this stream, and
 * clearing between plays takes effect on the next open. With no patch
 * registered this is an exact pass-through.
 */
class TocPatchDataSource(private val upstream: DataSource) : DataSource {
  private var position: Long = 0
  private var patchAtOpen: TocPatch? = null

  override fun open(dataSpec: DataSpec): Long {
    val length = upstream.open(dataSpec)
    position = dataSpec.position
    // The binding is checked here, at the one place every stream passes:
    // a patch registered for another Book or file is not this stream's,
    // whatever order registration and play happened to land in.
    val registered = AudioService.tocPatch
    patchAtOpen = if (registered != null &&
      (registered.uri.isEmpty() || registered.uri == dataSpec.uri?.toString())) {
      registered
    } else {
      null
    }
    // With a bound patch applied the stream length is reported as
    // unknown: a known length would let the extractor pick a seekable
    // table seeker (Xing or constant-bitrate) instead of the
    // frame-accurate index seeker these files need. The item's declared
    // duration still drives the UI clock.
    return if (patchAtOpen != null) -1L else length
  }

  override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
    val read = upstream.read(buffer, offset, length)
    if (read > 0) {
      val patch = patchAtOpen
      if (patch != null) {
        val readStart = position
        val readEnd = position + read
        // The corrected TOC bytes, where the read overlaps them.
        val patchEnd = patch.offset + patch.bytes.size
        if (readStart < patchEnd && readEnd > patch.offset) {
          val from = maxOf(readStart, patch.offset)
          val to = minOf(readEnd, patchEnd)
          var at = from
          while (at < to) {
            buffer[offset + (at - readStart).toInt()] =
              patch.bytes[(at - patch.offset).toInt()]
            at += 1
          }
        }
        // The Xing magic, erased so no table seeker is ever selected.
        if (patch.magicOffset >= 0) {
          val magicEnd = patch.magicOffset + 4
          if (readStart < magicEnd && readEnd > patch.magicOffset) {
            val from = maxOf(readStart, patch.magicOffset)
            val to = minOf(readEnd, magicEnd)
            var at = from
            while (at < to) {
              buffer[offset + (at - readStart).toInt()] = 0
              at += 1
            }
          }
        }
      }
      position += read
    }
    return read
  }

  override fun getUri() = upstream.uri

  override fun addTransferListener(transferListener: androidx.media3.datasource.TransferListener) {
    upstream.addTransferListener(transferListener)
  }

  override fun close() = upstream.close()
}
