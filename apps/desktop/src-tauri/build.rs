fn patch_android_manifest() {
    let manifest_path = std::path::Path::new("gen/android/app/src/main/AndroidManifest.xml");
    println!("cargo:rerun-if-changed={}", manifest_path.display());
    let Ok(mut content) = std::fs::read_to_string(manifest_path) else {
        return;
    };
    let original = content.clone();

    if content.contains("android:usesCleartextTraffic=\"${usesCleartextTraffic}\"") {
        content = content.replace(
            "android:usesCleartextTraffic=\"${usesCleartextTraffic}\"",
            "android:usesCleartextTraffic=\"true\"",
        );
    } else if content.contains("android:usesCleartextTraffic=\"false\"") {
        content = content.replace(
            "android:usesCleartextTraffic=\"false\"",
            "android:usesCleartextTraffic=\"true\"",
        );
    } else if !content.contains("android:usesCleartextTraffic=\"true\"")
        && content.contains("<application")
    {
        content = content.replace(
            "<application",
            "<application android:usesCleartextTraffic=\"true\"",
        );
    }

    for perm in [
        "android.permission.FOREGROUND_SERVICE",
        "android.permission.FOREGROUND_SERVICE_DATA_SYNC",
        "android.permission.POST_NOTIFICATIONS",
        "android.permission.WAKE_LOCK",
    ] {
        if !content.contains(perm) {
            let tag = format!("    <uses-permission android:name=\"{perm}\" />\n");
            if let Some(pos) = content.find("<application") {
                content.insert_str(pos, &tag);
            }
        }
    }

    if !content.contains("DownloadForegroundService") {
        let svc = "        <service android:name=\".DownloadForegroundService\" android:foregroundServiceType=\"dataSync\" android:exported=\"false\" />\n";
        if let Some(pos) = content.rfind("</application>") {
            content.insert_str(pos, svc);
        }
    }

    if !content.contains("android:scheme=\"magnet\"") {
        let intent = "            <intent-filter>\n                <action android:name=\"android.intent.action.VIEW\" />\n                <category android:name=\"android.intent.category.DEFAULT\" />\n                <category android:name=\"android.intent.category.BROWSABLE\" />\n                <data android:scheme=\"magnet\" />\n            </intent-filter>\n";
        if let Some(pos) = content.find("</activity>") {
            content.insert_str(pos, intent);
        }
    }

    if !content.contains("application/x-bittorrent") {
        let torrent_intent = concat!(
            "            <intent-filter>\n",
            "                <action android:name=\"android.intent.action.VIEW\" />\n",
            "                <category android:name=\"android.intent.category.DEFAULT\" />\n",
            "                <category android:name=\"android.intent.category.BROWSABLE\" />\n",
            "                <data android:scheme=\"file\" />\n",
            "                <data android:scheme=\"content\" />\n",
            "                <data android:scheme=\"http\" />\n",
            "                <data android:scheme=\"https\" />\n",
            "                <data android:mimeType=\"application/x-bittorrent\" />\n",
            "            </intent-filter>\n",
            "            <intent-filter>\n",
            "                <action android:name=\"android.intent.action.VIEW\" />\n",
            "                <category android:name=\"android.intent.category.DEFAULT\" />\n",
            "                <category android:name=\"android.intent.category.BROWSABLE\" />\n",
            "                <data android:scheme=\"file\" />\n",
            "                <data android:scheme=\"content\" />\n",
            "                <data android:scheme=\"http\" />\n",
            "                <data android:scheme=\"https\" />\n",
            "                <data android:host=\"*\" />\n",
            "                <data android:pathPattern=\".*\\\\.torrent\" />\n",
            "            </intent-filter>\n"
        );
        if let Some(pos) = content.find("</activity>") {
            content.insert_str(pos, torrent_intent);
        }
    }

    if content != original {
        let _ = std::fs::write(manifest_path, content);
    }
}

fn write_android_foreground_service() {
    let java_dir = std::path::Path::new("gen/android/app/src/main/java/com/adm/desktop");
    if !java_dir.exists() {
        return;
    }

    let svc_path = java_dir.join("DownloadForegroundService.kt");
    let svc_code = r#"package com.adm.desktop

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.MediaScannerConnection
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import org.json.JSONObject
import java.io.File
import java.io.FileInputStream
import java.util.Collections

class DownloadForegroundService : Service() {
    private val handler = Handler(Looper.getMainLooper())
    private var wakeLock: PowerManager.WakeLock? = null
    private val channelId = "adm_downloads"
    private val completedChannelId = "adm_completed"
    private val notifId = 1001
    private var idleTicks = 0
    private val notifiedCompleted = Collections.synchronizedSet(HashSet<String>())

    private val ticker = object : Runnable {
        override fun run() {
            updateNotificationFromStatus()
            handler.postDelayed(this, 1000)
        }
    }

    override fun onCreate() {
        super.onCreate()
        createChannels()
        val notif = buildNotification(channelId, "ADM Background Engine", "Checking transfers...", false, android.R.drawable.stat_sys_download)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(notifId, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        } else {
            startForeground(notifId, notif)
        }
        handler.post(ticker)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        idleTicks = 0
        return START_STICKY
    }

    override fun onDestroy() {
        handler.removeCallbacks(ticker)
        releaseWakeLock()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun createChannels() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            val ch = NotificationChannel(channelId, "Active Downloads", NotificationManager.IMPORTANCE_LOW)
            nm.createNotificationChannel(ch)
            val doneCh = NotificationChannel(completedChannelId, "Completed Downloads", NotificationManager.IMPORTANCE_DEFAULT)
            nm.createNotificationChannel(doneCh)
        }
    }

    private fun acquireWakeLock() {
        if (wakeLock == null) {
            val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
            wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "ADM::DownloadWakeLock")
            wakeLock?.setReferenceCounted(false)
        }
        if (wakeLock?.isHeld == false) {
            wakeLock?.acquire(60 * 60 * 1000L)
        }
    }

    private fun releaseWakeLock() {
        if (wakeLock?.isHeld == true) {
            wakeLock?.release()
        }
    }

    private var isForeground = true
    @Volatile
    private var isExporting = false

    private fun stopFg() {
        if (!isForeground) return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
            stopForeground(STOP_FOREGROUND_REMOVE)
        } else {
            @Suppress("DEPRECATION")
            stopForeground(true)
        }
        isForeground = false
    }

    private fun updateNotificationFromStatus() {
        processMediaStoreQueueAsync()
        try {
            val f = File(filesDir, "adm_notify_status.json")
            if (!f.exists()) return
            val obj = JSONObject(f.readText())
            val active = obj.optInt("active", 0)
            val title = obj.optString("title", "ADM Downloads")
            val text = obj.optString("text", "")
            val bgEnabled = obj.optBoolean("backgroundDownloadsEnabled", true)
            val liveNotifs = obj.optBoolean("liveProgressNotifications", true)
            val doneNotifs = obj.optBoolean("completionNotifications", true)
            val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

            if (doneNotifs) {
                val arr = obj.optJSONArray("completedEvents")
                if (arr != null) {
                    for (i in 0 until arr.length()) {
                        val ev = arr.optJSONObject(i) ?: continue
                        val evId = ev.optString("id", "")
                        if (evId.isEmpty() || !notifiedCompleted.add(evId)) continue
                        if (notifiedCompleted.size > 200) notifiedCompleted.clear()
                        val evTitle = ev.optString("title", "Download Complete")
                        val evText = ev.optString("text", "")
                        val doneNotif = buildNotification(
                            completedChannelId,
                            evTitle,
                            evText,
                            false,
                            android.R.drawable.stat_sys_download_done
                        )
                        nm.notify(2000 + (evId.hashCode() and 0x0FFF), doneNotif)
                    }
                }
            }

            if (active > 0 && bgEnabled) {
                idleTicks = 0
                acquireWakeLock()
                val notifTitle = if (liveNotifs) title else "ADM Background Engine"
                val notifText = if (liveNotifs) text else "Running in background"
                val notif = buildNotification(channelId, notifTitle, notifText, true, android.R.drawable.stat_sys_download)
                if (!isForeground) {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                        startForeground(notifId, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
                    } else {
                        startForeground(notifId, notif)
                    }
                    isForeground = true
                } else {
                    nm.notify(notifId, notif)
                }
            } else if (active > 0 && liveNotifs) {
                idleTicks = 0
                releaseWakeLock()
                stopFg()
                val notif = buildNotification(channelId, title, text, true, android.R.drawable.stat_sys_download)
                nm.notify(notifId, notif)
            } else {
                releaseWakeLock()
                idleTicks += 1
                if (idleTicks >= 3 || !bgEnabled) {
                    stopFg()
                    if (!liveNotifs || active == 0) {
                        nm.cancel(notifId)
                    }
                }
            }
        } catch (_: Exception) {
        }
    }

    private fun processMediaStoreQueueAsync() {
        if (isExporting) return
        val qFile = File(filesDir, "adm_mediastore_queue.txt")
        if (!qFile.exists()) return
        val procFile = File(filesDir, "adm_mediastore_queue.processing")
        if (!procFile.exists() && !qFile.renameTo(procFile)) return
        isExporting = true
        Thread {
            try {
                val lines = procFile.readLines().map { it.trim() }.filter { it.isNotEmpty() }.distinct()
                procFile.delete()
                @Suppress("DEPRECATION")
                val publicDlPath = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)?.absolutePath
                val appPrivateRoot = filesDir?.absolutePath
                for (path in lines) {
                    val src = File(path)
                    if (!src.exists() || !src.isFile) continue
                    val ext = src.extension.lowercase()
                    val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream"
                    val alreadyPublic = publicDlPath != null && src.absolutePath.startsWith(publicDlPath)
                    if (alreadyPublic) {
                        MediaScannerConnection.scanFile(this, arrayOf(src.absolutePath), arrayOf(mime), null)
                        continue
                    }
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                        val values = ContentValues().apply {
                            put(MediaStore.Downloads.DISPLAY_NAME, src.name)
                            put(MediaStore.Downloads.MIME_TYPE, mime)
                            put(MediaStore.Downloads.RELATIVE_PATH, "${Environment.DIRECTORY_DOWNLOADS}/ADM")
                            put(MediaStore.Downloads.IS_PENDING, 1)
                        }
                        val uri = contentResolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
                        if (uri != null) {
                            var copied = false
                            try {
                                contentResolver.openOutputStream(uri)?.use { out ->
                                    FileInputStream(src).use { inp -> inp.copyTo(out) }
                                    out.flush()
                                    copied = true
                                }
                                values.clear()
                                values.put(MediaStore.Downloads.IS_PENDING, 0)
                                contentResolver.update(uri, values, null, null)
                                if (copied && appPrivateRoot != null && src.absolutePath.startsWith(appPrivateRoot)) {
                                    src.delete()
                                }
                            } catch (_: Exception) {
                                try { contentResolver.delete(uri, null, null) } catch (_: Exception) {}
                            }
                        }
                    } else {
                        MediaScannerConnection.scanFile(this, arrayOf(src.absolutePath), arrayOf(mime), null)
                    }
                }
            } catch (_: Exception) {
            } finally {
                isExporting = false
            }
        }.start()
    }

    private fun buildNotification(chId: String, title: String, text: String, ongoing: Boolean, iconRes: Int): Notification {
        val openIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val pi = PendingIntent.getActivity(
            this,
            0,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Notification.Builder(this, chId)
        } else {
            @Suppress("DEPRECATION")
            Notification.Builder(this)
        }
        return builder
            .setContentTitle(title)
            .setContentText(text)
            .setSmallIcon(iconRes)
            .setOngoing(ongoing)
            .setAutoCancel(!ongoing)
            .setContentIntent(pi)
            .build()
    }
}
"#;
    let _ = std::fs::write(&svc_path, svc_code);

    let main_act_path = java_dir.join("MainActivity.kt");
    if main_act_path.exists() {
        let act_code = r#"package com.adm.desktop

import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.net.http.SslError
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.SslErrorHandler
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import org.json.JSONObject
import java.io.ByteArrayInputStream
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.util.Collections
import java.util.concurrent.Executors

class MainActivity : TauriActivity() {
  private val captureExecutor = Executors.newSingleThreadExecutor()
  private val seenMedia = Collections.synchronizedSet(HashSet<String>())
  @Volatile private var bridgePort: Int = 0
  @Volatile private var bridgeToken: String = ""
  @Volatile private var shieldsEnabled: Boolean = true
  @Volatile private var incognitoMode: Boolean = false
  @Volatile private var adHosts: Set<String> = emptySet()
  @Volatile private var customDomains: Set<String> = emptySet()
  @Volatile private var allowlist: Set<String> = emptySet()
  @Volatile private var currentPageHost: String = ""
  @Volatile private var lastBridgeLoadMs: Long = 0L
  private var pickedFolder: String = ""

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    enableEdgeToEdge()
    window.decorView.setBackgroundColor(Color.rgb(10, 10, 10))
    @Suppress("DEPRECATION")
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.VANILLA_ICE_CREAM) {
      window.statusBarColor = Color.rgb(10, 10, 10)
      window.navigationBarColor = Color.rgb(10, 10, 10)
    }
    WindowInsetsControllerCompat(window, window.decorView).apply {
      isAppearanceLightStatusBars = false
      isAppearanceLightNavigationBars = false
    }
    window.decorView.post {
      findViewById<View>(android.R.id.content)?.let { contentView ->
        contentView.setBackgroundColor(Color.rgb(10, 10, 10))
        ViewCompat.setOnApplyWindowInsetsListener(contentView) { view, insets ->
          val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.ime())
          view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
          WindowInsetsCompat.CONSUMED
        }
        ViewCompat.requestApplyInsets(contentView)
      }
      installCaptureWebViewClient()
    }
    if (Build.VERSION.SDK_INT >= 33) {
      try {
        val perm = "android.permission.POST_NOTIFICATIONS"
        if (checkSelfPermission(perm) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
          requestPermissions(arrayOf(perm), 101)
        }
      } catch (_: Exception) {
      }
    }
    handleIntent(intent)
    val svcIntent = Intent(this, DownloadForegroundService::class.java)
    try {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
        startForegroundService(svcIntent)
      } else {
        startService(svcIntent)
      }
    } catch (_: Exception) {
    }
  }

  private fun findWebView(view: View?): WebView? {
    if (view is WebView) return view
    if (view is ViewGroup) {
      for (i in 0 until view.childCount) {
        val found = findWebView(view.getChildAt(i))
        if (found != null) return found
      }
    }
    return null
  }

  private fun jsonArrayToSet(obj: JSONObject, key: String): Set<String> {
    val arr = obj.optJSONArray(key) ?: return emptySet()
    val out = HashSet<String>(arr.length())
    for (i in 0 until arr.length()) {
      val v = arr.optString(i, "").trim().lowercase()
      if (v.isNotEmpty()) out.add(v)
    }
    return out
  }

  private fun loadBridgeInfo(force: Boolean = false): Pair<Int, String>? {
    val now = System.currentTimeMillis()
    if (!force && bridgePort > 0 && bridgeToken.isNotEmpty() && (now - lastBridgeLoadMs) < 1500L) {
      return Pair(bridgePort, bridgeToken)
    }
    val candidates = listOfNotNull(
      filesDir?.let { File(it, "adm_capture_bridge.json") },
      getExternalFilesDir(null)?.let { File(it, "adm_capture_bridge.json") }
    )
    for (f in candidates) {
      if (f.exists()) {
        try {
          val obj = JSONObject(f.readText())
          val p = obj.optInt("port", 0)
          val t = obj.optString("token", "")
          if (p > 0 && t.isNotEmpty()) {
            bridgePort = p
            bridgeToken = t
            shieldsEnabled = obj.optBoolean("shields", true)
            incognitoMode = obj.optBoolean("incognito", false)
            val parsedAd = jsonArrayToSet(obj, "adHosts")
            if (parsedAd.isNotEmpty()) adHosts = parsedAd
            customDomains = jsonArrayToSet(obj, "customDomains")
            allowlist = jsonArrayToSet(obj, "allowlist")
            lastBridgeLoadMs = now
            return Pair(p, t)
          }
        } catch (_: Exception) {
        }
      }
    }
    return if (bridgePort > 0 && bridgeToken.isNotEmpty()) Pair(bridgePort, bridgeToken) else null
  }

  private fun hostMatchesSet(host: String, set: Set<String>): Boolean {
    if (host.isEmpty() || set.isEmpty()) return false
    if (set.contains(host)) return true
    var idx = host.indexOf('.')
    while (idx >= 0 && idx + 1 < host.length) {
      val suffix = host.substring(idx + 1)
      if (set.contains(suffix)) return true
      idx = host.indexOf('.', idx + 1)
    }
    return false
  }

  private fun isAdUrl(url: String): Boolean {
    if (!shieldsEnabled) return false
    if (hostMatchesSet(currentPageHost, allowlist)) return false
    return try {
      val host = URL(url).host.lowercase()
      if (host == "127.0.0.1" || host == "localhost" || host == "tauri.localhost") return false
      hostMatchesSet(host, customDomains) || hostMatchesSet(host, adHosts)
    } catch (_: Exception) {
      false
    }
  }

  private fun reportShieldBlocked() {
    captureExecutor.execute {
      val info = loadBridgeInfo() ?: return@execute
      try {
        val sb = StringBuilder("http://127.0.0.1:")
          .append(info.first)
          .append("/capture?token=")
          .append(URLEncoder.encode(info.second, "UTF-8"))
          .append("&blocked=1")
        val conn = URL(sb.toString()).openConnection() as HttpURLConnection
        conn.connectTimeout = 1000
        conn.readTimeout = 1000
        conn.requestMethod = "GET"
        conn.responseCode
        conn.disconnect()
      } catch (_: Exception) {
      }
    }
  }

  private fun looksLikeMediaUrl(url: String): Boolean {
    val low = url.lowercase()
    if (!low.startsWith("http://") && !low.startsWith("https://")) return false
    if (low.contains("127.0.0.1") || low.contains("tauri.localhost")) return false
    if (Regex("\\.(js|mjs|css|png|jpe?g|gif|svg|webp|ico|woff2?|ttf|eot|otf|ts|m4s|wasm)(\\?|$)").containsMatchIn(low)) return false
    if (Regex("(preview|thumb|thumbnail|teaser|ad_clip|vast|vmap)").containsMatchIn(low)) return false
    return Regex("\\.(m3u8|mpd|mp4|webm|mkv|mov|avi|m4v|mp3|m4a|aac|flac|wav|ogg|opus|vtt|srt|ass|ssa|pdf|doc|docx|ppt|pptx|xls|xlsx|epub|zip|rar|7z|tar\\.gz|tgz|iso|exe|msi|apk|torrent)(\\?|$)").containsMatchIn(low) ||
      low.contains("/videoplayback") ||
      low.contains("/api/timedtext") ||
      low.contains("mime=video") ||
      low.contains("mime%3dvideo") ||
      low.contains("mime=audio") ||
      low.contains("mime%3daudio") ||
      low.contains(".m3u8") ||
      low.contains(".mpd")
  }

  private fun isExtensionlessProbeCandidate(url: String, accept: String?): Boolean {
    val low = url.lowercase()
    if (!low.startsWith("http://") && !low.startsWith("https://")) return false
    if (low.contains("127.0.0.1") || low.contains("tauri.localhost")) return false
    if (Regex("\\.(js|mjs|css|png|jpe?g|gif|svg|webp|ico|woff2?|ttf|eot|otf|html?|xml|json|wasm)(\\?|$)").containsMatchIn(low)) return false
    val acc = accept?.lowercase() ?: ""
    if (acc.contains("video/") || acc.contains("audio/") || acc.contains("mpegurl") || acc.contains("dash+xml")) return true
    return low.contains("stream") || low.contains("playlist") || low.contains("manifest") || low.contains("video")
  }

  private fun sendToBridge(
    url: String,
    referer: String?,
    origin: String?,
    ua: String?,
    cookie: String?,
    ct: String? = null
  ) {
    val info = loadBridgeInfo() ?: return
    try {
      val sb = StringBuilder("http://127.0.0.1:")
        .append(info.first)
        .append("/capture?token=")
        .append(URLEncoder.encode(info.second, "UTF-8"))
        .append("&url=")
        .append(URLEncoder.encode(url, "UTF-8"))
      if (!referer.isNullOrEmpty()) sb.append("&ref=").append(URLEncoder.encode(referer, "UTF-8"))
      if (!origin.isNullOrEmpty()) sb.append("&origin=").append(URLEncoder.encode(origin, "UTF-8"))
      if (!ua.isNullOrEmpty()) sb.append("&ua=").append(URLEncoder.encode(ua, "UTF-8"))
      if (!cookie.isNullOrEmpty() && cookie.length <= 2048) sb.append("&cookie=").append(URLEncoder.encode(cookie, "UTF-8"))
      if (!ct.isNullOrEmpty()) sb.append("&ct=").append(URLEncoder.encode(ct, "UTF-8"))
      val conn = URL(sb.toString()).openConnection() as HttpURLConnection
      conn.connectTimeout = 1500
      conn.readTimeout = 1500
      conn.requestMethod = "GET"
      conn.responseCode
      conn.disconnect()
    } catch (_: Exception) {
    }
  }

  private fun forwardMediaUrl(
    url: String,
    referer: String?,
    origin: String?,
    ua: String?,
    cookie: String?,
    accept: String?
  ) {
    val direct = looksLikeMediaUrl(url)
    val probe = !direct && isExtensionlessProbeCandidate(url, accept)
    if (!direct && !probe) return
    synchronized(seenMedia) {
      if (seenMedia.contains(url)) return
      if (seenMedia.size > 500) seenMedia.clear()
      seenMedia.add(url)
    }
    captureExecutor.execute {
      if (direct) {
        sendToBridge(url, referer, origin, ua, cookie)
        return@execute
      }
      try {
        val head = URL(url).openConnection() as HttpURLConnection
        head.requestMethod = "HEAD"
        head.connectTimeout = 1500
        head.readTimeout = 1500
        if (!referer.isNullOrEmpty()) head.setRequestProperty("Referer", referer)
        if (!origin.isNullOrEmpty()) head.setRequestProperty("Origin", origin)
        if (!ua.isNullOrEmpty()) head.setRequestProperty("User-Agent", ua)
        if (!cookie.isNullOrEmpty()) head.setRequestProperty("Cookie", cookie)
        val ct = head.contentType?.lowercase() ?: ""
        head.disconnect()
        if (ct.startsWith("video/") || ct.startsWith("audio/") || ct.contains("mpegurl") || ct.contains("dash+xml") || ct.contains("application/pdf")) {
          sendToBridge(url, referer, origin, ua, cookie, ct)
        }
      } catch (_: Exception) {
      }
    }
  }

  private fun applyIncognitoMode(view: WebView?) {
    if (view == null) return
    try {
      val cm = CookieManager.getInstance()
      if (incognitoMode) {
        cm?.setAcceptCookie(false)
        cm?.removeSessionCookies(null)
        view.settings.saveFormData = false
        view.settings.cacheMode = WebSettings.LOAD_NO_CACHE
        WebStorage.getInstance().deleteAllData()
      } else {
        cm?.setAcceptCookie(true)
        view.settings.cacheMode = WebSettings.LOAD_DEFAULT
      }
    } catch (_: Exception) {
    }
  }

  private fun installCaptureWebViewClient() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
    loadBridgeInfo(true)
    val wv = findWebView(window.decorView) ?: return
    val orig = wv.webViewClient
    wv.webViewClient = object : WebViewClient() {
      override fun shouldInterceptRequest(view: WebView?, request: WebResourceRequest?): WebResourceResponse? {
        if (request != null) {
          val u = request.url?.toString() ?: ""
          if (!request.isForMainFrame && isAdUrl(u)) {
            reportShieldBlocked()
            return WebResourceResponse("text/plain", "utf-8", ByteArrayInputStream(ByteArray(0)))
          }
          val hdrs = request.requestHeaders
          val reqCookie = hdrs?.get("Cookie") ?: try { CookieManager.getInstance()?.getCookie(u) } catch (_: Exception) { null }
          forwardMediaUrl(
            u,
            hdrs?.get("Referer"),
            hdrs?.get("Origin"),
            hdrs?.get("User-Agent"),
            reqCookie,
            hdrs?.get("Accept")
          )
        }
        return orig.shouldInterceptRequest(view, request)
      }

      override fun shouldOverrideUrlLoading(view: WebView?, request: WebResourceRequest?): Boolean {
        return orig.shouldOverrideUrlLoading(view, request)
      }

      @Suppress("DEPRECATION")
      override fun shouldOverrideUrlLoading(view: WebView?, url: String?): Boolean {
        return orig.shouldOverrideUrlLoading(view, url)
      }

      override fun onPageStarted(view: WebView?, url: String?, favicon: Bitmap?) {
        loadBridgeInfo(true)
        try {
          if (url != null && (url.startsWith("http://") || url.startsWith("https://"))) {
            currentPageHost = URL(url).host.lowercase()
          }
        } catch (_: Exception) {
        }
        applyIncognitoMode(view)
        orig.onPageStarted(view, url, favicon)
      }

      override fun onPageFinished(view: WebView?, url: String?) {
        orig.onPageFinished(view, url)
      }

      override fun onReceivedError(view: WebView?, request: WebResourceRequest?, error: WebResourceError?) {
        orig.onReceivedError(view, request, error)
      }

      override fun onReceivedHttpError(view: WebView?, request: WebResourceRequest?, errorResponse: WebResourceResponse?) {
        orig.onReceivedHttpError(view, request, errorResponse)
      }

      override fun onReceivedSslError(view: WebView?, handler: SslErrorHandler?, error: SslError?) {
        orig.onReceivedSslError(view, handler, error)
      }

      override fun doUpdateVisitedHistory(view: WebView?, url: String?, isReload: Boolean) {
        orig.doUpdateVisitedHistory(view, url, isReload)
      }
    }
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    handleIntent(intent)
  }

  private fun handleIntent(intent: Intent?) {
    if (intent == null) return
    val uri = intent.data ?: return
    val data = uri.toString()
    val low = data.lowercase()
    val isTorrent = low.startsWith("magnet:?")
      || low.endsWith(".torrent")
      || low.contains(".torrent?")
      || intent.type?.lowercase() == "application/x-bittorrent"
    if (!isTorrent) return
    captureExecutor.execute {
      try {
        val resolved = if (low.startsWith("content://")) {
          val outFile = File(cacheDir, "intent_${System.currentTimeMillis()}.torrent")
          contentResolver.openInputStream(uri)?.use { inp ->
            outFile.outputStream().use { out -> inp.copyTo(out) }
          }
          if (outFile.exists() && outFile.length() > 0) outFile.absolutePath else return@execute
        } else if (low.startsWith("file://")) {
          uri.path ?: data
        } else {
          data
        }
        val qFile = File(filesDir, "adm_pending_intents.txt")
        synchronized(seenMedia) {
          qFile.appendText(resolved + "\n")
        }
      } catch (_: Exception) {
      }
    }
  }
}
"#;
        let _ = std::fs::write(&main_act_path, act_code);
    }
}

fn sync_android_icons() {
    let res_dir = std::path::Path::new("gen/android/app/src/main/res");
    if !res_dir.exists() {
        return;
    }
    let mipmaps: &[(&str, &[u8])] = &[
        ("mipmap-mdpi", include_bytes!("icons/android-48.png")),
        ("mipmap-hdpi", include_bytes!("icons/android-72.png")),
        ("mipmap-xhdpi", include_bytes!("icons/android-96.png")),
        ("mipmap-xxhdpi", include_bytes!("icons/android-144.png")),
        ("mipmap-xxxhdpi", include_bytes!("icons/android-192.png")),
    ];
    for (dir_name, bytes) in mipmaps {
        let dir = res_dir.join(dir_name);
        if dir.exists() {
            for file in [
                "ic_launcher.png",
                "ic_launcher_round.png",
                "ic_launcher_foreground.png",
            ] {
                let p = dir.join(file);
                if p.exists() && std::fs::read(&p).ok().as_deref() != Some(*bytes) {
                    let _ = std::fs::write(&p, bytes);
                }
            }
        }
    }
}

fn patch_android_gradle() {
    let maven_url =
        "https://raw.githubusercontent.com/rustls/rustls-platform-verifier/maven-archive/android-release-support/maven/";
    let maven_line = format!("        maven {{ url = uri(\"{maven_url}\") }}\n");

    let settings_path = std::path::Path::new("gen/android/settings.gradle.kts");
    println!("cargo:rerun-if-changed={}", settings_path.display());
    let mut added_to_settings = false;
    if let Ok(mut content) = std::fs::read_to_string(settings_path) {
        let original = content.clone();
        if content.contains("dependencyResolutionManagement") {
            added_to_settings = true;
            if !content.contains("rustls-platform-verifier") {
                if let Some(drm_pos) = content.find("dependencyResolutionManagement") {
                    if let Some(rel_repo) = content[drm_pos..].find("repositories {") {
                        let insert_pos = drm_pos + rel_repo + "repositories {".len();
                        content.insert(insert_pos, '\n');
                        content.insert_str(insert_pos + 1, &maven_line);
                    }
                }
            }
            if content != original {
                let _ = std::fs::write(settings_path, content);
            }
        }
    }

    if !added_to_settings {
        let root_gradle = std::path::Path::new("gen/android/build.gradle.kts");
        println!("cargo:rerun-if-changed={}", root_gradle.display());
        if let Ok(mut content) = std::fs::read_to_string(root_gradle) {
            let original = content.clone();
            if !content.contains("rustls-platform-verifier") {
                if let Some(all_pos) = content.find("allprojects") {
                    if let Some(rel_repo) = content[all_pos..].find("repositories {") {
                        let insert_pos = all_pos + rel_repo + "repositories {".len();
                        content.insert(insert_pos, '\n');
                        content.insert_str(insert_pos + 1, &maven_line);
                    }
                }
            }
            if content != original {
                let _ = std::fs::write(root_gradle, content);
            }
        }
    }

    let app_gradle = std::path::Path::new("gen/android/app/build.gradle.kts");
    println!("cargo:rerun-if-changed={}", app_gradle.display());
    if let Ok(mut content) = std::fs::read_to_string(app_gradle) {
        let original = content.clone();
        if !content.contains("org.rustls:rustls-platform-verifier") {
            if let Some(dep_pos) = content.find("dependencies {") {
                let insert_pos = dep_pos + "dependencies {".len();
                content.insert_str(
                    insert_pos,
                    "\n    implementation(\"org.rustls:rustls-platform-verifier:0.2.0\")",
                );
            }
        }
        if content != original {
            let _ = std::fs::write(app_gradle, content);
        }
    }
}

fn patch_android_proguard() {
    let app_dir = std::path::Path::new("gen/android/app");
    if !app_dir.exists() {
        return;
    }
    let proguard_path = app_dir.join("proguard-rules.pro");
    println!("cargo:rerun-if-changed={}", proguard_path.display());
    let mut content = std::fs::read_to_string(&proguard_path).unwrap_or_default();
    let original = content.clone();
    let rule1 = "-keep class org.rustls.platformverifier.** { *; }";
    let rule2 = "-keepclassmembers class org.rustls.platformverifier.** { *; }";
    if !content.contains(rule1) {
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        content.push_str(rule1);
        content.push('\n');
    }
    if !content.contains(rule2) {
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        content.push_str(rule2);
        content.push('\n');
    }
    if content != original {
        let _ = std::fs::write(&proguard_path, content);
    }
}

fn main() {
    patch_android_manifest();
    patch_android_gradle();
    patch_android_proguard();
    write_android_foreground_service();
    sync_android_icons();
    tauri_build::build()
}
