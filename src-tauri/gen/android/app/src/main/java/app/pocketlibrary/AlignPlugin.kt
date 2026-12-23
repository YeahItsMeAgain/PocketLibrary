package app.pocketlibrary

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.BatteryManager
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
class AlignStartArgs {
  var title: String = ""
  var detail: String = ""
  /** Permille for a determinate bar, or -1 for an indeterminate one. */
  var progress: Int = -1
}

@InvokeArg
class AlignUpdateArgs {
  var detail: String = ""
  var progress: Int = -1
}

/**
 * The command side of the alignment foreground service (ADR 0012).
 *
 * Every command is a plain intent to [AlignService], so the service owns the
 * notification and its lifetime and this class holds no alignment state. The
 * arguments are the words Rust already decided on; nothing here knows a Book,
 * a window or a queue. Rust starts the service from its own supervisor thread,
 * so a destroyed WebView cannot leave alignment without its wake lock.
 *
 * The service is started with `startForegroundService` because it must post its
 * notification within a few seconds of the call; later commands go through
 * `startService`, which is allowed while the service is already foreground.
 */
@TauriPlugin
class AlignPlugin(activity: Activity) : Plugin(activity) {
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
   * The supervisor retries on its own, and [onResume] starts this at once as
   * soon as a foreground-service start is allowed again.
   */
  private var pendingStart: Intent? = null

  override fun onResume(activity: AppCompatActivity) {
    host = activity
    flushPendingStart()
  }

  @Command
  fun startAlign(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(AlignStartArgs::class.java)
    } catch (error: Exception) {
      invoke.reject("The alignment request is invalid.", "invalid_request")
      return
    }

    requestNotificationPermission()

    val intent = AlignService.intent(host, AlignService.ACTION_START).apply {
      putExtra(AlignService.EXTRA_TITLE, args.title)
      putExtra(AlignService.EXTRA_DETAIL, args.detail)
      putExtra(AlignService.EXTRA_PROGRESS, args.progress)
    }
    try {
      startService(intent)
      pendingStart = null
      invoke.resolve(JSObject())
    } catch (error: IllegalStateException) {
      // Android 12+ refuses startForegroundService from the background. Work
      // continues in-process and the queue stays resumable; start the
      // notification on resume instead of latching the service unreachable.
      pendingStart = intent
      Log.i(TAG, "the alignment service start is deferred until the app resumes", error)
      val result = JSObject()
      result.put("deferred", true)
      invoke.resolve(result)
    } catch (error: Exception) {
      invoke.reject(
        error.message ?: "Android could not start the alignment service.",
        "alignService",
      )
    }
  }

  /**
   * Start or re-arm the service, using a plain start when it already owns a
   * foreground notification and a foreground start otherwise.
   */
  private fun startService(intent: Intent) {
    if (AlignService.active != null) {
      // A re-arm from the Rust supervisor while the service already owns the
      // notification: a plain startService is allowed from the background
      // and the service keeps its wake lock.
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
      Log.i(TAG, "the pending alignment service start is still deferred", error)
    } catch (error: Exception) {
      pendingStart = null
      Log.w(TAG, "the pending alignment service start failed", error)
    }
  }

  @Command
  fun updateAlign(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(AlignUpdateArgs::class.java)
    } catch (error: Exception) {
      invoke.reject("The alignment update is invalid.", "invalid_request")
      return
    }

    send(invoke, AlignService.ACTION_UPDATE) {
      it.putExtra(AlignService.EXTRA_DETAIL, args.detail)
      it.putExtra(AlignService.EXTRA_PROGRESS, args.progress)
    }
  }

  @Command
  fun stopAlign(invoke: Invoke) {
    send(invoke, AlignService.ACTION_STOP) {}
  }

  /**
   * The battery is a system fact Rust asks for, not alignment state this class
   * holds: the shell decides that below fifteen percent and unplugged the queue
   * should wait, and asks again before starting it.
   */
  @Command
  fun batteryState(invoke: Invoke) {
    val manager = host.getSystemService(Context.BATTERY_SERVICE) as? BatteryManager
    val capacity = manager?.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY) ?: -1
    val result = JSObject()
    // -1 means the property is unavailable; report full so a broken sensor can
    // never be the reason a person's book does not align.
    result.put("level", if (capacity in 0..100) capacity else 100)
    result.put("charging", manager?.isCharging ?: false)
    invoke.resolve(result)
  }

  /**
   * Hand one command to the running service. Nothing is started here: an
   * update for a service that already stopped has nothing to draw, and
   * starting one from the background would be refused on recent Android.
   */
  private fun send(
    invoke: Invoke,
    action: String,
    extras: (Intent) -> Unit,
  ) {
    if (action == AlignService.ACTION_STOP) {
      // The work is over: a deferred start must not resurrect it later.
      pendingStart = null
    }
    if (AlignService.active == null) {
      // A deferred START already carries the queue's request; fold a later
      // progress update into it so the notification is current when it can
      // finally start.
      pendingStart?.let(extras)
      val result = JSObject()
      result.put("deferred", true)
      invoke.resolve(result)
      return
    }
    try {
      val intent = AlignService.intent(host, action).apply(extras)
      host.startService(intent)
      invoke.resolve(JSObject())
    } catch (error: Exception) {
      invoke.reject(
        error.message ?: "The alignment service did not answer.",
        "alignService",
      )
    }
  }

  /**
   * Android 13+ needs `POST_NOTIFICATIONS` for the progress to be visible. The
   * work still runs without it; the shade is what is missing, so this asks once
   * at the first start rather than blocking the queue.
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
    const val TAG = "PocketLibraryAlign"
    const val NOTIFICATION_REQUEST = 42_010
  }
}
