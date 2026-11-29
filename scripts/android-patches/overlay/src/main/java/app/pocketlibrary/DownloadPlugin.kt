package app.pocketlibrary

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.util.Log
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
class DownloadPlugin(private val activity: Activity) : Plugin(activity) {
  @Command
  fun startDownload(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(DownloadStartArgs::class.java)
    } catch (error: Exception) {
      invoke.reject("The download request is invalid.", "invalid_request")
      return
    }

    if (DownloadService.exhausted) {
      // The dataSync allowance is spent in this process. Refusing here keeps
      // the system's refusal from surfacing as a crash out of startForeground.
      Log.w(TAG, "start refused: the dataSync allowance is spent")
      invoke.resolve(JSObject())
      return
    }

    requestNotificationPermission()

    try {
      val intent = DownloadService.intent(activity, DownloadService.ACTION_START).apply {
        putExtra(DownloadService.EXTRA_DOWNLOAD_ID, args.downloadId)
        putExtra(DownloadService.EXTRA_TITLE, args.title)
        if (args.totalBytes > 0) {
          putExtra(DownloadService.EXTRA_TOTAL_BYTES, args.totalBytes)
        }
      }
      ContextCompat.startForegroundService(activity, intent)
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
      val intent = DownloadService.intent(activity, action).apply(extras)
      activity.startService(intent)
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
      activity,
      Manifest.permission.POST_NOTIFICATIONS,
    ) == PackageManager.PERMISSION_GRANTED
    if (granted) return
    activity.runOnUiThread {
      ActivityCompat.requestPermissions(
        activity,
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
