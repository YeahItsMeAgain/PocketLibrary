package app.pocketlibrary

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.text.format.Formatter
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat

/**
 * The foreground service that keeps a BitTorrent download alive with the
 * screen off (ADR 0010).
 *
 * It owns three things and nothing else: an ongoing notification with a
 * determinate bar, a `PARTIAL_WAKE_LOCK`, and its own lifetime. It knows no
 * torrent, no infohash and no staging path — the engine, the queue and the
 * landing sink stay in Rust. The page drives it through [DownloadPlugin], and
 * the pause/cancel buttons call back into Rust through [DownloadBridge] so the
 * queue, not the service, decides what stopping means.
 *
 * ## Why `START_NOT_STICKY`
 *
 * A restart with a null intent cannot rebuild the work: the service holds no
 * torrent and cannot ask Rust to resume one, so the only thing a sticky restart
 * could do is post an empty notification over a transfer that is not running.
 * The queue is the durable record — the core pauses the engine and keeps
 * fastresume on a cancel, and `recover_downloads` requeues interrupted rows at
 * launch — so the service is disposable and is started again by the page.
 *
 * ## Why `onTaskRemoved` stops
 *
 * Keeping the process alive after the task is swiped is what tauri-apps/tauri
 * #15671 reports: the service holds the process, the activity is gone, and the
 * next launch draws a blank WebView because the surviving process never
 * re-initialises the page. A broken app on reopen is worse than a stopped
 * download, and the row it stops is resumable (Retry), so the task being
 * removed ends the transfer deliberately. Locking the screen or leaving the app
 * in Recents never calls this; only a swipe does.
 *
 * ## Android 15's dataSync cap
 *
 * `dataSync` runs for at most six hours in a twenty-four-hour window.
 * `onTimeout` is called when the quota is spent; the service cancels the row
 * through Rust and stops at once, because the system otherwise throws out of
 * the still-running service. The row is left resumable rather than requeued in
 * a loop, and [exhausted] refuses another start in this process so a new
 * enqueue cannot crash in `startForeground`. Resuming automatically once the
 * quota resets needs a scheduler this slice does not add.
 */
class DownloadService : Service() {
  companion object {
    const val ACTION_START = "app.pocketlibrary.action.DOWNLOAD_START"
    const val ACTION_PROGRESS = "app.pocketlibrary.action.DOWNLOAD_PROGRESS"
    const val ACTION_FINISH = "app.pocketlibrary.action.DOWNLOAD_FINISH"
    const val ACTION_STOP = "app.pocketlibrary.action.DOWNLOAD_STOP"
    private const val ACTION_PAUSE = "app.pocketlibrary.action.DOWNLOAD_PAUSE"
    private const val ACTION_CANCEL = "app.pocketlibrary.action.DOWNLOAD_CANCEL"

    const val EXTRA_DOWNLOAD_ID = "downloadId"
    const val EXTRA_TITLE = "title"
    const val EXTRA_TOTAL_BYTES = "totalBytes"
    const val EXTRA_BYTES = "bytes"
    const val EXTRA_MESSAGE = "message"

    private const val TAG = "PocketLibraryDownload"
    private const val CHANNEL_ID = "pocketlibrary-downloads"
    private const val NOTIFICATION_ID = 41_000
    private const val WAKE_LOCK_TAG = "PocketLibrary:download"
    private const val REQUEST_CONTENT = 41_001
    private const val REQUEST_PAUSE = 41_002
    private const val REQUEST_CANCEL = 41_003
    /** How long the detached completion line stays in the shade. */
    private const val COMPLETION_TIMEOUT_MS = 60_000L

    /** The running instance, or null; the plugin reads it to answer cheaply. */
    @Volatile
    internal var active: DownloadService? = null

    /**
     * True once Android 15's dataSync quota ran out in this process. A start
     * would throw out of `startForeground`, so the plugin refuses instead.
     */
    @Volatile
    internal var exhausted: Boolean = false

    internal fun intent(context: Context, action: String): Intent =
      Intent(context, DownloadService::class.java).setAction(action)
  }

  private var downloadId: Long? = null
  private var title = ""
  private var bytes = 0L
  private var totalBytes: Long? = null
  private var started = false
  private var wakeLock: PowerManager.WakeLock? = null

  private val notifications: NotificationManager
    get() = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

  override fun onCreate() {
    super.onCreate()
    active = this
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      val channel = NotificationChannel(
        CHANNEL_ID,
        "Downloads",
        NotificationManager.IMPORTANCE_LOW,
      ).apply {
        description = "Torrent downloads running with the screen off"
        setShowBadge(false)
        setSound(null, null)
      }
      notifications.createNotificationChannel(channel)
    }
  }

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    // A sticky recreate has no intent; there is no row to show, so it stops.
    if (intent == null) {
      if (!started) stopCleanly()
      return START_NOT_STICKY
    }

    when (intent.action) {
      ACTION_START -> {
        begin(
          id = intent.getLongExtra(EXTRA_DOWNLOAD_ID, 0L),
          title = intent.getStringExtra(EXTRA_TITLE) ?: "",
          total = if (intent.hasExtra(EXTRA_TOTAL_BYTES)) {
            intent.getLongExtra(EXTRA_TOTAL_BYTES, 0L)
          } else {
            null
          },
        )
      }
      ACTION_PROGRESS -> if (started) {
        bytes = intent.getLongExtra(EXTRA_BYTES, bytes).coerceAtLeast(0L)
        totalBytes = if (intent.hasExtra(EXTRA_TOTAL_BYTES)) {
          intent.getLongExtra(EXTRA_TOTAL_BYTES, 0L).takeIf { it > 0 }
        } else {
          totalBytes
        }
        // The lock can be dropped with the process frozen; take it again.
        holdWakeLock()
        post(notification(ongoing = true))
      }
      ACTION_FINISH -> if (started) finishDownload(intent.getStringExtra(EXTRA_MESSAGE))
      ACTION_STOP -> stopCleanly()
      ACTION_PAUSE -> pauseFromNotification()
      ACTION_CANCEL -> cancelFromNotification()
      // An action this build does not know: draw nothing rather than linger.
      else -> if (!started) stopCleanly()
    }
    return START_NOT_STICKY
  }

  /** Android 15 calls this when the six-hour dataSync allowance is spent. */
  override fun onTimeout(startId: Int) {
    Log.w(TAG, "the dataSync quota is spent; stopping so the queue can resume")
    exhausted = true
    DownloadBridge.notify(DownloadBridge.ACTION_TIMEOUT, downloadId)
    stopCleanly()
    super.onTimeout(startId)
  }

  /**
   * A swipe ends the transfer on purpose; see the class comment on
   * tauri-apps/tauri#15671. Force stop is a different path and kills the
   * process, which the queue's `recover_downloads` already handles.
   */
  override fun onTaskRemoved(rootIntent: Intent?) {
    DownloadBridge.notify(DownloadBridge.ACTION_TASK_REMOVED, downloadId)
    stopCleanly()
    super.onTaskRemoved(rootIntent)
  }

  override fun onDestroy() {
    releaseWakeLock()
    started = false
    active = null
    super.onDestroy()
  }

  private fun begin(id: Long, title: String, total: Long?) {
    if (started && downloadId == id) {
      // The page came back and asked again; keep the bytes it already has.
      this.title = title.ifBlank { this.title }
      totalBytes = total?.takeIf { it > 0 } ?: totalBytes
      holdWakeLock()
      post(notification(ongoing = true))
      return
    }

    downloadId = id
    this.title = title.ifBlank { "Downloading" }
    bytes = 0L
    totalBytes = total?.takeIf { it > 0 }
    started = true
    try {
      // API 34+ refuses a start whose type is not declared, and Android 15
      // refuses a dataSync start once the quota is spent. Both must not crash.
      ServiceCompat.startForeground(this, NOTIFICATION_ID, notification(true), foregroundType())
    } catch (error: Exception) {
      Log.w(TAG, "the download notification could not start", error)
      DownloadBridge.notify(DownloadBridge.ACTION_REFUSED, downloadId)
      stopCleanly()
      return
    }
    holdWakeLock()
  }

  private fun pauseFromNotification() {
    Log.i(TAG, "the person paused download $downloadId from the notification")
    DownloadBridge.notify(DownloadBridge.ACTION_PAUSE, downloadId)
    stopCleanly()
  }

  private fun cancelFromNotification() {
    Log.i(TAG, "the person cancelled download $downloadId from the notification")
    DownloadBridge.notify(DownloadBridge.ACTION_CANCEL, downloadId)
    stopCleanly()
  }

  /**
   * Show the completion line once, outside the foreground lifetime, so the
   * shade keeps a short record of where the bytes went.
   */
  private fun finishDownload(message: String?) {
    started = false
    releaseWakeLock()
    val done = baseBuilder()
      .setContentText(message?.takeIf { it.isNotBlank() } ?: "Download finished.")
      .setProgress(0, 0, false)
      .setOngoing(false)
      .setAutoCancel(true)
      .setTimeoutAfter(COMPLETION_TIMEOUT_MS)
      .build()
    notifications.notify(NOTIFICATION_ID, done)
    ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_DETACH)
    stopSelf()
  }

  private fun stopCleanly() {
    started = false
    downloadId = null
    releaseWakeLock()
    ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
    stopSelf()
  }

  private fun post(notification: Notification) {
    notifications.notify(NOTIFICATION_ID, notification)
  }

  private fun notification(ongoing: Boolean): Notification {
    val builder = baseBuilder()
      .setContentText(progressText())
      .setOngoing(ongoing)
      .setOnlyAlertOnce(true)
    val total = totalBytes
    if (total != null) {
      val permille = ((bytes.coerceAtMost(total) * 1_000) / total).toInt()
      builder.setProgress(1_000, permille, false)
    } else {
      builder.setProgress(0, 0, true)
    }
    if (ongoing) {
      builder
        .addAction(0, "Pause", actionIntent(ACTION_PAUSE, REQUEST_PAUSE))
        .addAction(0, "Cancel", actionIntent(ACTION_CANCEL, REQUEST_CANCEL))
    }
    return builder.build()
  }

  private fun baseBuilder(): NotificationCompat.Builder =
    NotificationCompat.Builder(this, CHANNEL_ID)
      .setSmallIcon(android.R.drawable.stat_sys_download)
      .setContentTitle(title)
      .setCategory(NotificationCompat.CATEGORY_PROGRESS)
      .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
      .setShowWhen(false)
      .setSilent(true)
      .setContentIntent(contentIntent())

  private fun progressText(): String {
    val total = totalBytes
    return if (total != null && total > 0) {
      val percent = ((bytes.coerceAtMost(total) * 100) / total).toInt()
      "$percent% · ${Formatter.formatShortFileSize(this, bytes)} of " +
        Formatter.formatShortFileSize(this, total)
    } else {
      Formatter.formatShortFileSize(this, bytes) + " downloaded"
    }
  }

  private fun contentIntent(): PendingIntent {
    val launch = Intent(this, MainActivity::class.java).apply {
      flags = Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP
    }
    return PendingIntent.getActivity(
      this,
      REQUEST_CONTENT,
      launch,
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
  }

  private fun actionIntent(action: String, requestCode: Int): PendingIntent =
    PendingIntent.getService(
      this,
      requestCode,
      intent(this, action),
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

  private fun foregroundType(): Int =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
      ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
    } else {
      0
    }

  /**
   * `PARTIAL_WAKE_LOCK` keeps the CPU running with the screen off so the
   * engine's sockets and disk writes are not frozen. It is released on finish,
   * stop, timeout and task removal, so it never outlives the transfer; the one
   * leak left is a process kill, which releases it with the process.
   */
  @SuppressLint("WakelockTimeout")
  private fun holdWakeLock() {
    val power = getSystemService(Context.POWER_SERVICE) as PowerManager
    val lock = wakeLock ?: power
      .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, WAKE_LOCK_TAG)
      .apply { setReferenceCounted(false) }
      .also { wakeLock = it }
    if (!lock.isHeld) lock.acquire()
  }

  private fun releaseWakeLock() {
    wakeLock?.let { lock -> if (lock.isHeld) lock.release() }
    wakeLock = null
  }
}
