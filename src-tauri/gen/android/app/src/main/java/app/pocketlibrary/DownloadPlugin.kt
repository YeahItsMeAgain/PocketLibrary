package app.pocketlibrary

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.util.Log
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

@InvokeArg
class DownloadStartArgs {
  var downloadId: Long = 0
  var title: String = ""
  /** The torrent's size, or 0 when the metadata has not declared one. */
  var totalBytes: Long = 0
}

@InvokeArg
class DownloadProgressArgs {
  var bytes: Long = 0
  /** The torrent's size, or 0 when the metadata has not declared one. */
  var totalBytes: Long = 0
}

@InvokeArg
class DownloadFinishArgs {
  var message: String = ""
}

/**
 * The command side of the download foreground service (ADR 0010).
 *
 * Every command is a plain intent to [DownloadService], so the service owns the
 * notification and its lifetime and this class holds no state but the activity.
 * Nothing here knows what is being transferred: the arguments are a label, a
 * byte counter and a total, and the service only draws them.
 *
 * The service is started with `startForegroundService` because it must post its
 * notification within a few seconds of the call; the later commands go through
 * `startService`, which is allowed while the service is already foreground.
 * Android 12+ refuses a foreground-service start from the background; that is
 * not fatal to the queue, so the latest START is kept pending and flushed when
 * the activity resumes.
 */
@TauriPlugin
class DownloadPlugin(activity: Activity) : Plugin(activity) {
  /**
   * The activity commands are sent from. It is replaced in [onResume] because
   * the WebView may be recreated in a surviving process (a swipe, a rotation,
   * low memory): the plugin instance lives on, but the old Activity is gone.
   */
  private var host: Activity = activity

  /** Ask once per process; a queue re-arm must never re-prompt the person. */
  private var notificationPermissionAsked = false

  /**
   * The latest START Android refused while the app was in the background.
   * The queue watcher retries on its own, and [onResume] starts this at once
   * as soon as a foreground-service start is allowed again.
   */
  private var pendingStart: Intent? = null

  override fun onResume(activity: AppCompatActivity) {
    host = activity
    flushPendingStart()
  }

  @Command
  fun startDownload(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(DownloadStartArgs::class.java)
    } catch (error: Exception) {
      invoke.reject("The download request is invalid.", "invalid_request")
      return
    }

    requestNotificationPermission()

    val intent = DownloadService.intent(host, DownloadService.ACTION_START).apply {
      putExtra(DownloadService.EXTRA_DOWNLOAD_ID, args.downloadId)
      putExtra(DownloadService.EXTRA_TITLE, args.title)
      if (args.totalBytes > 0) {
        putExtra(DownloadService.EXTRA_TOTAL_BYTES, args.totalBytes)
      }
    }
    try {
      startService(intent)
      pendingStart = null
      invoke.resolve(JSObject())
    } catch (error: IllegalStateException) {
      // Android 12+ refuses startForegroundService from the background. Keep
      // the transfer row going and start the notification on resume instead
      // of failing the command and logging the service unreachable.
      pendingStart = intent
      Log.i(TAG, "the download service start is deferred until the app resumes", error)
      val result = JSObject()
      result.put("deferred", true)
      invoke.resolve(result)
    } catch (error: Exception) {
      invoke.reject(
        error.message ?: "Android could not start the download service.",
        "downloadService",
      )
    }
  }

  /**
   * Start or re-arm the service, using a plain start when it already owns a
   * foreground notification and a foreground start otherwise.
   */
  private fun startService(intent: Intent) {
    if (DownloadService.active != null) {
      // A re-arm from the queue watcher while the service already owns the
      // notification: a plain startService is allowed from the background
      // and the service keeps its bytes and wake lock.
      host.startService(intent)
    } else {
      ContextCompat.startForegroundService(host, intent)
    }
  }

  private fun flushPendingStart() {
    val intent = pendingStart ?: return
    try {
      startService(intent)
      pendingStart = null
    } catch (error: IllegalStateException) {
      Log.i(TAG, "the pending download service start is still deferred", error)
    } catch (error: Exception) {
      pendingStart = null
      Log.w(TAG, "the pending download service start failed", error)
    }
  }

  @Command
  fun updateProgress(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(DownloadProgressArgs::class.java)
    } catch (error: Exception) {
      invoke.reject("The download progress is invalid.", "invalid_request")
      return
    }

    send(invoke, DownloadService.ACTION_PROGRESS) {
      it.putExtra(DownloadService.EXTRA_BYTES, args.bytes)
      if (args.totalBytes > 0) {
        it.putExtra(DownloadService.EXTRA_TOTAL_BYTES, args.totalBytes)
      }
    }
  }

  @Command
  fun finishDownload(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(DownloadFinishArgs::class.java)
    } catch (error: Exception) {
      invoke.reject("The download message is invalid.", "invalid_request")
      return
    }

    send(invoke, DownloadService.ACTION_FINISH) {
      it.putExtra(DownloadService.EXTRA_MESSAGE, args.message)
    }
  }

  @Command
  fun stopDownload(invoke: Invoke) {
    send(invoke, DownloadService.ACTION_STOP) {}
  }

  /**
   * Hand one command to the running service. Nothing is started here: an
   * update for a service that already finished has nothing to draw, and
   * starting one from the background would be refused on recent Android.
   */
  private fun send(
    invoke: Invoke,
    action: String,
    extras: (Intent) -> Unit,
  ) {
    if (action == DownloadService.ACTION_STOP || action == DownloadService.ACTION_FINISH) {
      // The transfer is over: a deferred start must not resurrect it later.
      pendingStart = null
    }
    if (DownloadService.active == null) {
      // A deferred START already carries the queue's request; fold a later
      // progress update into it so the notification is current when it can
      // finally start.
      pendingStart?.let(extras)
      invoke.resolve(JSObject())
      return
    }
    try {
      val intent = DownloadService.intent(host, action).apply(extras)
      host.startService(intent)
      invoke.resolve(JSObject())
    } catch (error: Exception) {
      invoke.reject(
        error.message ?: "The download service did not answer.",
        "downloadService",
      )
    }
  }

  /**
   * Android 13+ needs `POST_NOTIFICATIONS` for the progress to be visible. The
   * transfer still runs without it; the shade is what is missing, so this asks
   * once at the first start rather than blocking the download.
   */
  private fun requestNotificationPermission() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
    val granted = ContextCompat.checkSelfPermission(
      host,
      Manifest.permission.POST_NOTIFICATIONS,
    ) == PackageManager.PERMISSION_GRANTED
    if (granted || notificationPermissionAsked) return
    notificationPermissionAsked = true
    host.runOnUiThread {
      ActivityCompat.requestPermissions(
        host,
        arrayOf(Manifest.permission.POST_NOTIFICATIONS),
        NOTIFICATION_REQUEST,
      )
    }
  }

  private companion object {
    const val TAG = "PocketLibraryDownload"
    const val NOTIFICATION_REQUEST = 41_010
  }
}
