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
 * neither leaks nor double-registers).
 *
 * Registration alone is not trusted to deliver the first classification:
 * on device the initial `onAvailable` can arrive before capabilities
 * exist (`getNetworkCapabilities` returns null), no later
 * `onCapabilitiesChanged` is guaranteed when nothing changes, and this
 * plugin may not even be constructed until the first service command.
 * So every registration/resume/start also *snapshots* the active
 * network synchronously (`activeNetwork` + its capabilities), and Rust
 * pulls a `refreshConnectivity` snapshot whenever its state is still
 * Unknown — the gate polls `pack_status` every 450 ms, so a missed
 * first fire retries within a tick instead of parking forever.
 * `ACCESS_NETWORK_STATE` (a normal permission, declared by the patch
 * applier) is what registration requires.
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

  /**
   * The latest START Android refused while the app was in the background.
   * The supervisor retries on its own, and [onResume] starts this at once as
   * soon as a foreground-service start is allowed again.
   */
  private var pendingStart: Intent? = null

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
      // The default network went away, but another may already be the
      // default (a Wi-Fi/cellular handover): snapshot whatever is active
      // now instead of reporting offline unconditionally.
      reportActiveNetwork()
    }

    private fun reportCapabilities(network: Network) {
      val capabilities = connectivityManager().getNetworkCapabilities(network)
      if (capabilities == null) {
        // `onAvailable` beat the capabilities into existence. Fall back
        // to the active-network snapshot; if that is also capability-
        // less, nothing is reported (the supervisor stays Unknown) and
        // the next callback or Rust refresh pull retries — guessing
        // here could either block a download on Wi-Fi or spend mobile
        // data on a guess.
        reportActiveNetwork()
      } else {
        reportCapabilities(capabilities)
      }
    }

  }

  private fun reportCapabilities(capabilities: NetworkCapabilities?) {
    if (capabilities == null) {
      Log.d(TAG, "network capabilities not available yet; snapshot will retry")
      return
    }
    val online = capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
    // Owner call (2026-12-11): a validated Wi-Fi/Ethernet connection counts
    // as unmetered for the mandatory first-launch download, even when the
    // network does not assert NOT_METERED (some routers/carriers omit it,
    // which left the gate parked on "Download anyway" at home). Cellular
    // stays metered unless the system says NOT_METERED, so mobile data is
    // still never spent without the sized override.
    val localUnmetered =
      capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED) &&
        (capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
          capabilities.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET))
    val metered =
      online &&
        !capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) &&
        !localUnmetered
    // Transports in the log line are the device evidence if a network
    // is ever classified unexpectedly (e.g. Wi-Fi without NOT_METERED
    // really is a metered hotspot; cellular as the default network
    // really is mobile data).
    val detail =
      "wifi=${capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)}" +
        " cellular=${capabilities.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)}" +
        " ethernet=${capabilities.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)}" +
        " vpn=${capabilities.hasTransport(NetworkCapabilities.TRANSPORT_VPN)}" +
        " validated=${capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)}" +
        " notMetered=${capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)}"
    reportState(online, metered, detail)
  }

  private fun reportState(online: Boolean, metered: Boolean, detail: String? = null) {
    val key = "$online/$metered"
    if (key == lastConnectivity) return
    lastConnectivity = key
    Log.i(TAG, "connectivity online=$online metered=$metered $detail")
    PackBridge.notifyConnectivity(online, metered)
  }

  // Register at construction, not only on resume/first start: the
  // mandatory first-launch Assets gate auto-starts downloads based on the
  // supervisor's connectivity classification, so the callback must be live
  // before any pack command is sent. Registration alone does not resolve
  // the supervisor's boot-time Unknown (its first fire can carry no
  // capabilities, and this plugin may be constructed lazily), so
  // registration is paired with a synchronous active-network snapshot.
  init {
    ensureConnectivityCallback()
  }

  override fun onResume(activity: AppCompatActivity) {
    host = activity
    ensureConnectivityCallback()
    flushPendingStart()
  }

  private fun connectivityManager(): ConnectivityManager =
    host.applicationContext.getSystemService(
      Context.CONNECTIVITY_SERVICE,
    ) as ConnectivityManager

  /**
   * Snapshot the active network's classification right now, without
   * waiting for a callback. Reports go through the same dedup as
   * callback reports, so polling this is cheap: only a real change
   * crosses JNI. No active network is a genuine offline report; an
   * active network whose capabilities are not available yet reports
   * nothing (Rust stays Unknown and the next snapshot retries).
   */
  private fun reportActiveNetwork() {
    try {
      val manager = connectivityManager()
      val network = manager.activeNetwork
      if (network == null) {
        reportState(online = false, metered = false, detail = "no active network")
      } else {
        reportCapabilities(manager.getNetworkCapabilities(network))
      }
    } catch (error: Exception) {
      Log.w(TAG, "the active network could not be snapshotted", error)
    }
  }

  /**
   * Register the default-network callback once per process, and snapshot
   * the active network on every call (init, resume, first start, Rust
   * refresh pull). A refused registration (no `ACCESS_NETWORK_STATE`)
   * only costs the metered policy its live signal: the supervisor then
   * waits for an explicit tap (with its override) instead of
   * auto-resuming, which is the safe direction, so the failure is
   * logged, not fatal — the snapshots still classify the connection at
   * each pull even without the callback.
   */
  private fun ensureConnectivityCallback() {
    if (connectivityRegistered.compareAndSet(false, true)) {
      try {
        connectivityManager().registerDefaultNetworkCallback(networkCallback)
      } catch (error: Exception) {
        connectivityRegistered.set(false)
        Log.w(TAG, "the network callback could not be registered", error)
      }
    }
    reportActiveNetwork()
  }

  /**
   * Rust's pull when its supervisor is still Unknown: forces this plugin
   * (and therefore registration + snapshot) into existence and retries
   * the classification synchronously. The gate's 450 ms `pack_status`
   * poll drives it until the classification lands.
   */
  @Command
  fun refreshConnectivity(invoke: Invoke) {
    ensureConnectivityCallback()
    invoke.resolve(JSObject())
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
    try {
      startService(intent)
      pendingStart = null
      invoke.resolve(JSObject())
    } catch (error: IllegalStateException) {
      // Android 12+ refuses startForegroundService from the background. Keep
      // the pack queued and start the notification on resume instead of
      // failing the command and logging the service unreachable.
      pendingStart = intent
      Log.i(TAG, "the pack service start is deferred until the app resumes", error)
      val result = JSObject()
      result.put("deferred", true)
      invoke.resolve(result)
    } catch (error: Exception) {
      invoke.reject(
        error.message ?: "Android could not start the pack service.",
        "packService",
      )
    }
  }

  /**
   * Start or re-arm the service, using a plain start when it already owns a
   * foreground notification and a foreground start otherwise.
   */
  private fun startService(intent: Intent) {
    if (PackService.active != null) {
      // A re-arm from the Rust watcher while the service already owns
      // the notification: a plain startService is allowed from the
      // background and the service keeps its place.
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
      Log.i(TAG, "the pending pack service start is still deferred", error)
    } catch (error: Exception) {
      pendingStart = null
      Log.w(TAG, "the pending pack service start failed", error)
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
    if (action == PackService.ACTION_STOP || action == PackService.ACTION_FINISH) {
      // The transfer is over: a deferred start must not resurrect it later.
      pendingStart = null
    }
    if (PackService.active == null) {
      // A deferred START already carries the queue's request; fold a later
      // progress update into it so the notification is current when it can
      // finally start.
      pendingStart?.let(extras)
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
