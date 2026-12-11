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
 * The foreground service that keeps a pack download alive when the person
 * leaves the Assets screen (dataSync, `stopWithTask=false` — registered by
 * the patch applier, like [DownloadService]).
 *
 * It is a view of pack state and nothing else: a notification, a partial
 * wake lock while bytes are moving, and its own lifetime. It knows no
 * bundle layout, no URL and no `.part` path — the Rust supervisor in
 * `pack_service` owns intent, the metered policy and the transfer, and
 * the Pause/Cancel buttons call back into it through [PackBridge]. While
 * a pack waits for Wi-Fi the service stays up (so the person sees why,
 * and can cancel from the shade) but releases the wake lock: there is no
 * CPU work to protect until the network returns, and the supervisor
 * drives the waiting -> downloading transition itself.
 *
 * `START_NOT_STICKY`, as with [DownloadService]: a system restart with a
 * null intent cannot rebuild a transfer it does not own, and the Rust
 * watcher re-arms a live one every thirty seconds.
 */
class PackService : Service() {
  companion object {
    const val ACTION_START = "app.pocketlibrary.action.PACK_START"
    const val ACTION_PROGRESS = "app.pocketlibrary.action.PACK_PROGRESS"
    const val ACTION_FINISH = "app.pocketlibrary.action.PACK_FINISH"
    const val ACTION_STOP = "app.pocketlibrary.action.PACK_STOP"
    private const val ACTION_PAUSE = "app.pocketlibrary.action.PACK_PAUSE"
    private const val ACTION_CANCEL = "app.pocketlibrary.action.PACK_CANCEL"

    const val EXTRA_BUNDLE_ID = "bundleId"
    const val EXTRA_TITLE = "title"
    const val EXTRA_BYTES = "bytes"
    const val EXTRA_TOTAL_BYTES = "totalBytes"
    const val EXTRA_DETAIL = "detail"
    const val EXTRA_WAITING = "waiting"
    const val EXTRA_MESSAGE = "message"

    private const val TAG = "PocketLibraryPack"
    private const val CHANNEL_ID = "pocketlibrary-packs"
    private const val NOTIFICATION_ID = 43_000
    private const val WAKE_LOCK_TAG = "PocketLibrary:pack"
    private const val REQUEST_CONTENT = 43_001
    private const val REQUEST_PAUSE = 43_002
    private const val REQUEST_CANCEL = 43_003
    /** How long the detached completion line stays in the shade. */
    private const val COMPLETION_TIMEOUT_MS = 60_000L

    /** The running instance, or null; the plugin reads it to answer cheaply. */
    @Volatile
    internal var active: PackService? = null

    internal fun intent(context: Context, action: String): Intent =
      Intent(context, PackService::class.java).setAction(action)
  }

  private var bundleId: String? = null
  private var title = ""
  private var bytes = 0L
  private var totalBytes: Long? = null
  private var detail = ""
  private var waiting = false
  private var started = false
  private var wakeLock: PowerManager.WakeLock? = null
  private var wakeLockLossReported = false

  private val notifications: NotificationManager
    get() = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

  override fun onCreate() {
    super.onCreate()
    active = this
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      val channel = NotificationChannel(
        CHANNEL_ID,
        "Model downloads",
        NotificationManager.IMPORTANCE_LOW,
      ).apply {
        description = "Model pack downloads running with the screen off"
        setShowBadge(false)
        setSound(null, null)
      }
      notifications.createNotificationChannel(channel)
    }
  }

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    // A sticky recreate has no intent; there is no pack to show, so it stops.
    if (intent == null) {
      if (!started) stopCleanly()
      return START_NOT_STICKY
    }

    when (intent.action) {
      ACTION_START -> begin(
        id = intent.getStringExtra(EXTRA_BUNDLE_ID) ?: "",
        title = intent.getStringExtra(EXTRA_TITLE) ?: "",
        done = intent.getLongExtra(EXTRA_BYTES, 0L).coerceAtLeast(0L),
        total = if (intent.hasExtra(EXTRA_TOTAL_BYTES)) {
          intent.getLongExtra(EXTRA_TOTAL_BYTES, 0L).takeIf { it > 0 }
        } else {
          null
        },
        detail = intent.getStringExtra(EXTRA_DETAIL) ?: "",
        waiting = intent.getBooleanExtra(EXTRA_WAITING, false),
      )
      ACTION_PROGRESS -> if (started) {
        title = intent.getStringExtra(EXTRA_TITLE)?.takeIf { it.isNotBlank() } ?: title
        bytes = intent.getLongExtra(EXTRA_BYTES, bytes).coerceAtLeast(0L)
        totalBytes = if (intent.hasExtra(EXTRA_TOTAL_BYTES)) {
          intent.getLongExtra(EXTRA_TOTAL_BYTES, 0L).takeIf { it > 0 }
        } else {
          totalBytes
        }
        detail = intent.getStringExtra(EXTRA_DETAIL) ?: detail
        waiting = intent.getBooleanExtra(EXTRA_WAITING, waiting)
        refreshWakeLock()
        post(notification(ongoing = true))
      }
      ACTION_FINISH -> if (started) finishPack(intent.getStringExtra(EXTRA_MESSAGE))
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
    Log.w(TAG, "the dataSync quota is spent; stopping so the download can resume later")
    PackBridge.notify(PackBridge.ACTION_TIMEOUT, bundleId)
    stopCleanly()
    super.onTimeout(startId)
  }

  /**
   * A swipe is recorded for diagnostics and deliberately does nothing
   * else: `stopWithTask=false` keeps the service (and with it the Rust
   * process and its transfer) alive, exactly as for downloads.
   */
  override fun onTaskRemoved(rootIntent: Intent?) {
    Log.i(TAG, "the task was removed; keeping pack $bundleId running")
    PackBridge.notify(PackBridge.ACTION_TASK_REMOVED, bundleId)
    if (started && !waiting) refreshWakeLock()
    super.onTaskRemoved(rootIntent)
  }

  override fun onDestroy() {
    if (started) {
      Log.w(TAG, "the service was destroyed with pack $bundleId running")
      PackBridge.notify(PackBridge.ACTION_SERVICE_LOST, bundleId)
    }
    releaseWakeLock()
    started = false
    active = null
    super.onDestroy()
  }

  private fun begin(
    id: String,
    title: String,
    done: Long,
    total: Long?,
    detail: String,
    waiting: Boolean,
  ) {
    if (started && bundleId == id) {
      // The supervisor re-armed (or the page came back): keep the place,
      // refresh the drawing, retake or release the lock for the new phase.
      this.title = title.ifBlank { this.title }
      bytes = done
      totalBytes = total ?: totalBytes
      this.detail = detail
      this.waiting = waiting
      refreshWakeLock()
      post(notification(ongoing = true))
      return
    }

    bundleId = id
    this.title = title.ifBlank { "Downloading models" }
    bytes = done
    totalBytes = total
    this.detail = detail
    this.waiting = waiting
    wakeLockLossReported = false
    started = true
    try {
      // API 34+ refuses a start whose type is not declared, and Android 15
      // refuses a dataSync start once the quota is spent. Both must not crash.
      ServiceCompat.startForeground(this, NOTIFICATION_ID, notification(true), foregroundType())
    } catch (error: Exception) {
      Log.w(TAG, "the pack notification could not start", error)
      PackBridge.notify(PackBridge.ACTION_REFUSED, bundleId)
      stopCleanly()
      return
    }
    refreshWakeLock()
  }

  private fun pauseFromNotification() {
    Log.i(TAG, "the person paused pack $bundleId from the notification")
    PackBridge.notify(PackBridge.ACTION_PAUSE, bundleId)
    stopCleanly()
  }

  private fun cancelFromNotification() {
    Log.i(TAG, "the person cancelled pack $bundleId from the notification")
    PackBridge.notify(PackBridge.ACTION_CANCEL, bundleId)
    stopCleanly()
  }

  /**
   * Show the completion/failure line once, outside the foreground
   * lifetime, so the shade keeps a short record of the outcome.
   */
  private fun finishPack(message: String?) {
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
    bundleId = null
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
    if (!waiting && total != null) {
      val permille = ((bytes.coerceAtMost(total) * 1_000) / total).toInt()
      builder.setProgress(1_000, permille, false)
    } else {
      builder.setProgress(0, 0, waiting)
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
    if (waiting) {
      return detail.takeIf { it.isNotBlank() } ?: "Waiting for Wi-Fi"
    }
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

  /** Hold the lock only while bytes move; a waiting pack needs none. */
  private fun refreshWakeLock() {
    if (started && !waiting) {
      holdWakeLock()
    } else {
      releaseWakeLock()
    }
  }

  /**
   * `PARTIAL_WAKE_LOCK` keeps the CPU running with the screen off so the
   * transfer's sockets and disk writes are not frozen. Released when the
   * pack waits, finishes or stops; a swipe no longer releases it.
   */
  @SuppressLint("WakelockTimeout")
  private fun holdWakeLock() {
    val power = getSystemService(Context.POWER_SERVICE) as PowerManager
    val lock = wakeLock ?: power
      .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, WAKE_LOCK_TAG)
      .apply { setReferenceCounted(false) }
      .also { wakeLock = it }
    if (!lock.isHeld) lock.acquire()
    if (!lock.isHeld) {
      if (!wakeLockLossReported) {
        wakeLockLossReported = true
        Log.w(TAG, "the partial wake lock is not held; the CPU may sleep")
        PackBridge.notify(PackBridge.ACTION_WAKE_LOCK_LOST, bundleId)
      }
    } else if (wakeLockLossReported) {
      wakeLockLossReported = false
      Log.i(TAG, "the partial wake lock is held again")
    }
  }

  private fun releaseWakeLock() {
    wakeLock?.let { lock -> if (lock.isHeld) lock.release() }
    wakeLock = null
  }
}
