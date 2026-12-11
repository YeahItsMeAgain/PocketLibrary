package app.pocketlibrary

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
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
import java.util.concurrent.atomic.AtomicBoolean

@InvokeArg
class PackStartArgs {
  var bundleId: String = ""
  var title: String = ""
  var bytes: Long = 0
  /** The bundle's installed-basis size, or 0 when there is nothing to count. */
  var totalBytes: Long = 0
  /** Waiting-for-Wi-Fi wording; empty while bytes are moving. */
  var detail: String = ""
  /** True while the pack is waiting on the network instead of downloading. */
  var waiting: Boolean = false
}

@InvokeArg
class PackProgressArgs {
  var bundleId: String = ""
  var title: String = ""
  var bytes: Long = 0
  var totalBytes: Long = 0
  var detail: String = ""
  var waiting: Boolean = false
}

@InvokeArg
class PackFinishArgs {
  var message: String = ""
}

/**
 * The command side of the pack foreground service, plus the connectivity
 * bridge (tap-first/metered policy).
 *
 * Service commands are plain intents to [PackService], modelled on
 * [DownloadPlugin]: the service owns the notification and its lifetime,
 * this class holds no pack state. `startPack` is only ever sent from the
 * Rust supervisor, whose first send follows the person's visible Download
 * tap — the watcher re-arms after that are plain `startService` calls
 * while the service is already foreground.
 *
 * Connectivity is the supervisor's other input. One
 * [ConnectivityManager.NetworkCallback] on the default network reports
 * online/metered changes into Rust through [PackBridge]: unmetered
 * regained resumes a pack the person tapped, metered or lost pauses it
 * (its `.part` is kept by the Rust fetcher). Registration happens once
 * per process (on the application context, so an activity recreation
 * neither leaks nor double-registers); the callback fires immediately
 * with the current network, so the supervisor's boot-time `Unknown`
 * resolves on first resume. `ACCESS_NETWORK_STATE` (a normal permission,
 * declared by the patch applier) is what registration requires.
 */
@TauriPlugin
class PackPlugin(activity: Activity) : Plugin(activity) {
  /**
   * The activity commands are sent from. It is replaced in [onResume]
   * because the WebView may be recreated in a surviving process.
   */
  private var host: Activity = activity

  /** Ask once per process; a supervisor re-arm must never re-prompt. */
  private var notificationPermissionAsked = false

  private val connectivityRegistered = AtomicBoolean(false)

  /** The last classification delivered, so a capabilities flapping between
   *  networks does not spam the Rust supervisor with JNI calls. */
  @Volatile
  private var lastConnectivity: String? = null

  private val networkCallback = object : ConnectivityManager.NetworkCallback() {
    override fun onAvailable(network: Network) {
      reportCapabilities(network)
    }

    override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
      reportCapabilities(capabilities)
    }

    override fun onLost(network: Network) {
      reportState(online = false, metered = false)
    }

    private fun reportCapabilities(network: Network) {
      val manager = host.applicationContext.getSystemService(
        Context.CONNECTIVITY_SERVICE,
      ) as ConnectivityManager
      reportCapabilities(manager.getNetworkCapabilities(network))
    }

    private fun reportCapabilities(capabilities: NetworkCapabilities?) {
      // No capabilities yet: `onCapabilitiesChanged` follows immediately
      // with them, and guessing metered/unmetered here could either block
      // a download on Wi-Fi or spend mobile data on a guess.
      if (capabilities == null) return
      val online = capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
      val metered =
        online && !capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
      reportState(online, metered)
    }

    private fun reportState(online: Boolean, metered: Boolean) {
      val key = "$online/$metered"
      if (key == lastConnectivity) return
      lastConnectivity = key
      PackBridge.notifyConnectivity(online, metered)
    }
  }

  // Register at construction, not only on resume/first start: the
  // mandatory first-launch Assets gate auto-starts downloads based on the
  // supervisor's connectivity classification, so the callback must be live
  // before any pack command is sent. Registration fires immediately with
  // the current network, resolving the supervisor's boot-time Unknown.
  init {
    ensureConnectivityCallback()
  }

  override fun onResume(activity: AppCompatActivity) {
    host = activity
    ensureConnectivityCallback()
  }

  /**
   * Register the default-network callback once per process. A refused
   * registration (no `ACCESS_NETWORK_STATE`) only costs the metered
   * policy its live signal: the supervisor then waits for an explicit
   * tap (with its override) instead of auto-resuming, which is the safe
   * direction, so the failure is logged, not fatal.
   */
  private fun ensureConnectivityCallback() {
    if (!connectivityRegistered.compareAndSet(false, true)) return
    try {
      val manager = host.applicationContext.getSystemService(
        Context.CONNECTIVITY_SERVICE,
      ) as ConnectivityManager
      manager.registerDefaultNetworkCallback(networkCallback)
    } catch (error: Exception) {
      connectivityRegistered.set(false)
      Log.w(TAG, "the network callback could not be registered", error)
    }
  }

  @Command
  fun startPack(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(PackStartArgs::class.java)
    } catch (error: Exception) {
      invoke.reject("The pack request is invalid.", "invalid_request")
      return
    }

    requestNotificationPermission()
    ensureConnectivityCallback()

    try {
      val intent = PackService.intent(host, PackService.ACTION_START).apply {
        putExtra(PackService.EXTRA_BUNDLE_ID, args.bundleId)
        putExtra(PackService.EXTRA_TITLE, args.title)
        putExtra(PackService.EXTRA_BYTES, args.bytes)
        if (args.totalBytes > 0) {
          putExtra(PackService.EXTRA_TOTAL_BYTES, args.totalBytes)
        }
        putExtra(PackService.EXTRA_DETAIL, args.detail)
        putExtra(PackService.EXTRA_WAITING, args.waiting)
      }
      if (PackService.active != null) {
        // A re-arm from the Rust watcher while the service already owns
        // the notification: a plain startService is allowed from the
        // background and the service keeps its place.
        host.startService(intent)
      } else {
        ContextCompat.startForegroundService(host, intent)
      }
      invoke.resolve(JSObject())
    } catch (error: Exception) {
      invoke.reject(
        error.message ?: "Android could not start the pack service.",
        "packService",
      )
    }
  }

  @Command
  fun updatePackProgress(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(PackProgressArgs::class.java)
    } catch (error: Exception) {
      invoke.reject("The pack progress is invalid.", "invalid_request")
      return
    }

    send(invoke, PackService.ACTION_PROGRESS) {
      it.putExtra(PackService.EXTRA_BUNDLE_ID, args.bundleId)
      it.putExtra(PackService.EXTRA_TITLE, args.title)
      it.putExtra(PackService.EXTRA_BYTES, args.bytes)
      if (args.totalBytes > 0) {
        it.putExtra(PackService.EXTRA_TOTAL_BYTES, args.totalBytes)
      }
      it.putExtra(PackService.EXTRA_DETAIL, args.detail)
      it.putExtra(PackService.EXTRA_WAITING, args.waiting)
    }
  }

  @Command
  fun finishPack(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(PackFinishArgs::class.java)
    } catch (error: Exception) {
      invoke.reject("The pack message is invalid.", "invalid_request")
      return
    }

    send(invoke, PackService.ACTION_FINISH) {
      it.putExtra(PackService.EXTRA_MESSAGE, args.message)
    }
  }

  @Command
  fun stopPack(invoke: Invoke) {
    send(invoke, PackService.ACTION_STOP) {}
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
    if (PackService.active == null) {
      invoke.resolve(JSObject())
      return
    }
    try {
      val intent = PackService.intent(host, action).apply(extras)
      host.startService(intent)
      invoke.resolve(JSObject())
    } catch (error: Exception) {
      invoke.reject(
        error.message ?: "The pack service did not answer.",
        "packService",
      )
    }
  }

  /**
   * Android 13+ needs `POST_NOTIFICATIONS` for the progress to be
   * visible. The download still runs without it; the shade is what is
   * missing, so this asks once at the first start rather than blocking.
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
    const val TAG = "PocketLibraryPack"
    const val NOTIFICATION_REQUEST = 43_010
  }
}
