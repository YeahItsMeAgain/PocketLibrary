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
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat

/**
 * The foreground service that keeps narration alignment running with the screen
 * off (ADR 0012).
 *
 * It owns three things and nothing else: an ongoing notification whose words
 * Rust supplies, a `PARTIAL_WAKE_LOCK`, and its own lifetime. It knows no Book,
 * no window and no queue — the aligner, the order and `queue.json` stay in
 * Rust. The shell's supervisor thread starts and updates it through
 * [AlignPlugin], and the Stop button calls back into Rust through [AlignBridge]
 * so the queue, not the service, decides what stopping means.
 *
 * ## Why `specialUse`
 *
 * Alignment is computation: it is not a transfer (`dataSync`), playback
 * (`mediaPlayback`) or a camera/microphone/location use, and `mediaProcessing`
 * is for producing media files. Android 14+ requires a type, so `specialUse` is
 * the honest one, declared in the manifest with its justification property.
 *
 * ## Why `START_NOT_STICKY`
 *
 * A restart with a null intent cannot rebuild the work: the service holds no
 * queue and cannot ask Rust to resume one, so a sticky restart could only post
 * an empty notification over work that is not running. The queue file is the
 * durable record and the next launch's `AlignQueue::kick` resumes it, so the
 * service is disposable and the Rust supervisor starts it again.
 *
 * ## Why `onTaskRemoved` keeps running
 *
 * Swiping the task must not end alignment. The Rust shell refuses the process
 * exit while the service is up, and [MainActivity.onResume] asks it to attach a
 * fresh window to the new activity through [WindowBridge], so a swipe only
 * records a diagnostic event. The queue and the wake lock stay untouched.
 *
 * ## Android's foreground-service allowance
 *
 * `specialUse` has no daily cap on Android 15, but the platform is allowed to
 * time any foreground service out in future versions. `onTimeout` therefore
 * pauses the queue through Rust and stops at once rather than being thrown out
 * of a still-running service. The pending windows stay on disk.
 */
class AlignService : Service() {
  companion object {
    const val ACTION_START = "app.pocketlibrary.action.ALIGN_START"
    const val ACTION_UPDATE = "app.pocketlibrary.action.ALIGN_UPDATE"
    const val ACTION_STOP = "app.pocketlibrary.action.ALIGN_STOP"
    private const val ACTION_PAUSE = "app.pocketlibrary.action.ALIGN_PAUSE"

    const val EXTRA_TITLE = "title"
    const val EXTRA_DETAIL = "detail"
    const val EXTRA_PROGRESS = "progress"

    private const val TAG = "PocketLibraryAlign"
    private const val CHANNEL_ID = "pocketlibrary-alignment"
    private const val NOTIFICATION_ID = 42_000
    private const val WAKE_LOCK_TAG = "PocketLibrary:align"
    private const val REQUEST_CONTENT = 42_001
    private const val REQUEST_STOP = 42_002
    /**
     * How often to take the wake lock again when no update is arriving. A
     * vendor power manager can disable a lock it considers abusive; the service
     * must not depend on the next update to notice.
     */
    private const val WAKE_LOCK_RECHECK_MS = 5 * 60_000L

    /** The running instance, or null; the plugin reads it to answer cheaply. */
    @Volatile
    internal var active: AlignService? = null

    internal fun intent(context: Context, action: String): Intent =
      Intent(context, AlignService::class.java).setAction(action)
  }

  private var title = ""
  private var detail = ""
  private var progress = -1
  private var started = false
  private var wakeLock: PowerManager.WakeLock? = null
  private var wakeLockLossReported = false
  private val wakeLockHandler = Handler(Looper.getMainLooper())
  private val wakeLockRecheck = Runnable { if (started) refreshWakeLock() }

  private val notifications: NotificationManager
    get() = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

  override fun onCreate() {
    super.onCreate()
    active = this
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      val channel = NotificationChannel(
        CHANNEL_ID,
        "Alignment",
        NotificationManager.IMPORTANCE_LOW,
      ).apply {
        description = "Narration alignment running with the screen off"
        setShowBadge(false)
        setSound(null, null)
      }
      notifications.createNotificationChannel(channel)
    }
  }

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    // A sticky recreate has no intent; there is no queue to show, so it stops.
    if (intent == null) {
      if (!started) stopCleanly()
      return START_NOT_STICKY
    }

    when (intent.action) {
      ACTION_START -> {
        begin(
          title = intent.getStringExtra(EXTRA_TITLE) ?: "",
          detail = intent.getStringExtra(EXTRA_DETAIL) ?: "",
          permille = intent.getIntExtra(EXTRA_PROGRESS, -1),
        )
      }
      ACTION_UPDATE -> if (started) {
        detail = intent.getStringExtra(EXTRA_DETAIL) ?: detail
        progress = intent.getIntExtra(EXTRA_PROGRESS, progress)
        refreshWakeLock()
        post(notification())
      }
      ACTION_STOP -> stopCleanly()
      ACTION_PAUSE -> pauseFromNotification()
      // An action this build does not know: draw nothing rather than linger.
      else -> if (!started) stopCleanly()
    }
    return START_NOT_STICKY
  }

  /** Called when the platform's foreground-service allowance is spent. */
  override fun onTimeout(startId: Int) {
    Log.w(TAG, "the foreground-service allowance is spent; pausing so the queue can resume")
    AlignBridge.notify(AlignBridge.ACTION_TIMEOUT)
    stopCleanly()
    super.onTimeout(startId)
  }

  /**
   * A swipe is recorded for diagnostics and deliberately does nothing else:
   * the process, the queue and the wake lock survive it, and the next launch
   * attaches a window to the new activity (see the class comment).
   */
  override fun onTaskRemoved(rootIntent: Intent?) {
    Log.i(TAG, "the task was removed; keeping alignment running")
    AlignBridge.notify(AlignBridge.ACTION_TASK_REMOVED)
    if (started) refreshWakeLock()
    super.onTaskRemoved(rootIntent)
  }

  override fun onDestroy() {
    if (started) {
      // Only a stop the service did not ask for reaches here with live work:
      // the system stopped the FGS, or the process is going away. The queue
      // file keeps the pending windows for the next launch.
      Log.w(TAG, "the service was destroyed with alignment running")
      AlignBridge.notify(AlignBridge.ACTION_SERVICE_LOST)
    }
    wakeLockHandler.removeCallbacks(wakeLockRecheck)
    releaseWakeLock()
    started = false
    active = null
    super.onDestroy()
  }

  private fun begin(title: String, detail: String, permille: Int) {
    if (started) {
      // A re-arm came back while the service already owns the notification:
      // keep the lock and just redraw with the newest words.
      this.title = title.ifBlank { this.title }
      this.detail = detail.ifBlank { this.detail }
      progress = permille
      refreshWakeLock()
      post(notification())
      return
    }

    this.title = title.ifBlank { "Aligning your narration" }
    this.detail = detail
    progress = permille
    started = true
    try {
      // API 34+ refuses a start whose type is not declared, and the system can
      // refuse a background start. Neither must crash the app.
      ServiceCompat.startForeground(this, NOTIFICATION_ID, notification(), foregroundType())
    } catch (error: Exception) {
      Log.w(TAG, "the alignment notification could not start", error)
      AlignBridge.notify(AlignBridge.ACTION_REFUSED, error.message)
      stopCleanly()
      return
    }
    refreshWakeLock()
  }

  private fun pauseFromNotification() {
    Log.i(TAG, "the person stopped alignment from the notification")
    AlignBridge.notify(AlignBridge.ACTION_PAUSE)
    stopCleanly()
  }

  private fun stopCleanly() {
    started = false
    wakeLockHandler.removeCallbacks(wakeLockRecheck)
    releaseWakeLock()
    ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
    stopSelf()
  }

  private fun post(notification: Notification) {
    notifications.notify(NOTIFICATION_ID, notification)
  }

  private fun notification(): Notification {
    val builder = baseBuilder()
      .setContentText(detail)
      .setOngoing(true)
      .setOnlyAlertOnce(true)
      .addAction(0, "Stop", actionIntent(ACTION_PAUSE, REQUEST_STOP))
    if (progress in 0..1_000) {
      builder.setProgress(1_000, progress, false)
    } else {
      builder.setProgress(0, 0, true)
    }
    return builder.build()
  }

  private fun baseBuilder(): NotificationCompat.Builder =
    NotificationCompat.Builder(this, CHANNEL_ID)
      .setSmallIcon(android.R.drawable.stat_notify_sync)
      .setContentTitle(title)
      .setCategory(NotificationCompat.CATEGORY_PROGRESS)
      .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
      .setShowWhen(false)
      .setSilent(true)
      .setContentIntent(contentIntent())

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
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
      ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
    } else {
      0
    }

  /**
   * Drop and take the lock again.
   *
   * A repeated `acquire()` on the same binder keeps a lock the power manager
   * disabled (a cached process state, deep idle or an OEM freeze) disabled; a
   * fresh binder makes it re-evaluate. The recheck and every update use this so
   * a disabled lock can come back on its own.
   */
  private fun refreshWakeLock() {
    releaseWakeLock()
    holdWakeLock()
  }

  /**
   * `PARTIAL_WAKE_LOCK` keeps the CPU running with the screen off so the
   * aligner's ONNX session and disk reads are not frozen. The lock is released
   * on stop, pause and timeout; a swipe no longer releases it. The one leak
   * left is a process kill, which releases it with the process.
   *
   * A lock that still cannot be held after acquiring is reported once, so the
   * diagnostic log says why alignment stalled.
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
        AlignBridge.notify(AlignBridge.ACTION_WAKE_LOCK_LOST)
      }
    } else if (wakeLockLossReported) {
      wakeLockLossReported = false
      Log.i(TAG, "the partial wake lock is held again")
    }
    wakeLockHandler.removeCallbacks(wakeLockRecheck)
    if (started) wakeLockHandler.postDelayed(wakeLockRecheck, WAKE_LOCK_RECHECK_MS)
  }

  private fun releaseWakeLock() {
    wakeLock?.let { lock -> if (lock.isHeld) lock.release() }
    wakeLock = null
  }
}
