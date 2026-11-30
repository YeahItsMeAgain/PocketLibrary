package app.pocketlibrary

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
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

  override fun onResume(activity: AppCompatActivity) {
    host = activity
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

    try {
      val intent = DownloadService.intent(host, DownloadService.ACTION_START).apply {
        putExtra(DownloadService.EXTRA_DOWNLOAD_ID, args.downloadId)
        putExtra(DownloadService.EXTRA_TITLE, args.title)
        if (args.totalBytes > 0) {
          putExtra(DownloadService.EXTRA_TOTAL_BYTES, args.totalBytes)
        }
      }
      if (DownloadService.active != null) {
        // A re-arm from the queue watcher while the service already owns the
        // notification: a plain startService is allowed from the background
        // and the service keeps its bytes and wake lock.
        host.startService(intent)
      } else {
        ContextCompat.startForegroundService(host, intent)
      }
      invoke.resolve(JSObject())
    } catch (error: Exception) {
      invoke.reject(
        error.message ?: "Android could not start the download service.",
        "downloadService",
      )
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
    if (DownloadService.active == null) {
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
    const val NOTIFICATION_REQUEST = 41_010
  }
}
