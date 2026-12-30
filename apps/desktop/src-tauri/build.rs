fn patch_android_manifest() {
    let manifest_path = std::path::Path::new("gen/android/app/src/main/AndroidManifest.xml");
    println!("cargo:rerun-if-changed={}", manifest_path.display());
    if let Some(res_main_dir) = manifest_path.parent() {
        let xml_dir = res_main_dir.join("res/xml");
        let nsc_path = xml_dir.join("network_security_config.xml");
        let nsc_xml = concat!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n",
            "<network-security-config>\n",
            "    <base-config cleartextTrafficPermitted=\"true\" />\n",
            "    <domain-config cleartextTrafficPermitted=\"true\">\n",
            "        <domain includeSubdomains=\"false\">127.0.0.1</domain>\n",
            "        <domain includeSubdomains=\"false\">localhost</domain>\n",
            "    </domain-config>\n",
            "</network-security-config>\n"
        );
        if res_main_dir.exists()
            && std::fs::read_to_string(&nsc_path).ok().as_deref() != Some(nsc_xml)
        {
            let _ = std::fs::create_dir_all(&xml_dir);
            let _ = std::fs::write(&nsc_path, nsc_xml);
        }
        let fp_path = xml_dir.join("file_paths.xml");
        let fp_xml = concat!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n",
            "<paths>\n",
            "    <external-path name=\"external_files\" path=\".\" />\n",
            "    <external-files-path name=\"external_app_files\" path=\".\" />\n",
            "    <files-path name=\"app_files\" path=\".\" />\n",
            "    <cache-path name=\"app_cache\" path=\".\" />\n",
            "</paths>\n"
        );
        if res_main_dir.exists()
            && std::fs::read_to_string(&fp_path).ok().as_deref() != Some(fp_xml)
        {
            let _ = std::fs::create_dir_all(&xml_dir);
            let _ = std::fs::write(&fp_path, fp_xml);
        }
    }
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

    if !content.contains("android:networkSecurityConfig=") && content.contains("<application") {
        content = content.replace(
            "<application",
            "<application android:networkSecurityConfig=\"@xml/network_security_config\"",
        );
    }

    for perm in [
        "android.permission.FOREGROUND_SERVICE",
        "android.permission.FOREGROUND_SERVICE_DATA_SYNC",
        "android.permission.POST_NOTIFICATIONS",
        "android.permission.WAKE_LOCK",
        "android.permission.ACCESS_NETWORK_STATE",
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

    if !content.contains("androidx.core.content.FileProvider") {
        let provider = concat!(
            "        <provider\n",
            "            android:name=\"androidx.core.content.FileProvider\"\n",
            "            android:authorities=\"${applicationId}.fileprovider\"\n",
            "            android:exported=\"false\"\n",
            "            android:grantUriPermissions=\"true\">\n",
            "            <meta-data\n",
            "                android:name=\"android.support.FILE_PROVIDER_PATHS\"\n",
            "                android:resource=\"@xml/file_paths\" />\n",
            "        </provider>\n"
        );
        if let Some(pos) = content.rfind("</application>") {
            content.insert_str(pos, provider);
        }
    }

    let find_main_activity_end = |xml: &str| -> Option<usize> {
        let marker = xml
            .find(".MainActivity")
            .or_else(|| xml.find("MainActivity"))?;
        xml[marker..].find("</activity>").map(|rel| marker + rel)
    };

    if !content.contains("android:scheme=\"magnet\"") {
        let intent = "            <intent-filter>\n                <action android:name=\"android.intent.action.VIEW\" />\n                <category android:name=\"android.intent.category.DEFAULT\" />\n                <category android:name=\"android.intent.category.BROWSABLE\" />\n                <data android:scheme=\"magnet\" />\n            </intent-filter>\n";
        if let Some(pos) = find_main_activity_end(&content).or_else(|| content.find("</activity>"))
        {
            content.insert_str(pos, intent);
        }
    }

    if content.contains("android:pathPattern=\".*\\\\.torrent\"") {
        content = content.replace(
            "android:pathPattern=\".*\\\\.torrent\"",
            "android:pathPattern=\".*\\.torrent\"",
        );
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
            "                <data android:pathPattern=\".*\\.torrent\" />\n",
            "            </intent-filter>\n"
        );
        if let Some(pos) = find_main_activity_end(&content).or_else(|| content.find("</activity>"))
        {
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
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.provider.MediaStore
import android.util.Log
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
    private val notifiedCompleted = LinkedHashSet<String>()
    private var networkCallback: ConnectivityManager.NetworkCallback? = null

    private val ticker = object : Runnable {
        override fun run() {
            updateNotificationFromStatus()
            if (!isStopped) {
                handler.postDelayed(this, 1000)
            }
        }
    }

    @Volatile
    private var isStopped = false

    override fun onCreate() {
        super.onCreate()
        createChannels()
        val notif = buildNotification(channelId, "ADM Background Engine", "Checking transfers...", false, android.R.drawable.stat_sys_download)
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                startForeground(notifId, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
            } else {
                startForeground(notifId, notif)
            }
        } catch (e: Exception) {
            Log.w("ADMService", "startForeground rejected on restart: ${e.message}")
            isForeground = false
            isStopped = true
            stopSelf()
            return
        }
        registerNetworkWatcher()
        handler.post(ticker)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        idleTicks = 0
        isStopped = false
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        isStopped = true
        handler.removeCallbacks(ticker)
        unregisterNetworkWatcher()
        releaseWakeLock()
        super.onDestroy()
    }

    private fun registerNetworkWatcher() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.N) return
        try {
            val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager ?: return
            val cb = object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: android.net.Network) {
                    updateWifiState()
                    try { File(filesDir, "adm_network_online.txt").writeText("online") } catch (_: Exception) {}
                }
                override fun onCapabilitiesChanged(network: android.net.Network, caps: NetworkCapabilities) {
                    updateWifiState()
                    try { File(filesDir, "adm_network_online.txt").writeText("online") } catch (_: Exception) {}
                }
                override fun onLost(network: android.net.Network) {
                    updateWifiState()
                    try { File(filesDir, "adm_network_online.txt").writeText("offline") } catch (_: Exception) {}
                }
            }
            cm.registerDefaultNetworkCallback(cb)
            networkCallback = cb
        } catch (_: Exception) {
        }
    }

    private fun unregisterNetworkWatcher() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.N) return
        try {
            val cb = networkCallback ?: return
            val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
            cm?.unregisterNetworkCallback(cb)
            networkCallback = null
        } catch (_: Exception) {
        }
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

    @Synchronized
    private fun updateWifiState() {
        try {
            val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
            val onWifi = if (cm != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
                val net = cm.activeNetwork
                val caps = if (net != null) cm.getNetworkCapabilities(net) else null
                caps?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true ||
                    caps?.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) == true
            } else {
                true
            }
            File(filesDir, "adm_wifi_state.txt").writeText(if (onWifi) "wifi" else "metered")
        } catch (_: Exception) {
        }
    }

    private fun updateNotificationFromStatus() {
        updateWifiState()
        processMediaStoreQueueAsync()
        try {
            val f = File(filesDir, "adm_notify_status.json")
            if (!f.exists()) {
                idleTicks += 1
                if (idleTicks >= 5) {
                    stopFg()
                    isStopped = true
                    handler.removeCallbacks(ticker)
                    stopSelf()
                }
                return
            }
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
                        val added = synchronized(notifiedCompleted) {
                            if (evId.isEmpty() || !notifiedCompleted.add(evId)) {
                                false
                            } else {
                                while (notifiedCompleted.size > 200) {
                                    val it = notifiedCompleted.iterator()
                                    if (it.hasNext()) {
                                        it.next()
                                        it.remove()
                                    } else break
                                }
                                true
                            }
                        }
                        if (!added) continue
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
                    if (!isExporting) {
                        isStopped = true
                        handler.removeCallbacks(ticker)
                        stopSelf()
                    }
                }
            }
        } catch (_: Exception) {
        }
    }

    private fun admSubfolderForExt(ext: String): String {
        return when (ext) {
            "mp4", "mkv", "webm", "mov", "avi", "m4v", "flv", "3gp", "ts" -> "${Environment.DIRECTORY_DOWNLOADS}/ADM/Videos"
            "mp3", "m4a", "aac", "flac", "wav", "ogg", "opus" -> "${Environment.DIRECTORY_DOWNLOADS}/ADM/Audio"
            "vtt", "srt", "ass", "ssa", "sub" -> "${Environment.DIRECTORY_DOWNLOADS}/ADM/Subtitles"
            "pdf", "doc", "docx", "ppt", "pptx", "xls", "xlsx", "epub", "txt", "csv" -> "${Environment.DIRECTORY_DOWNLOADS}/ADM/Documents"
            else -> "${Environment.DIRECTORY_DOWNLOADS}/ADM"
        }
    }

    private fun mimeForExt(ext: String): String {
        return when (ext) {
            "mp4", "m4v" -> "video/mp4"
            "ts" -> "video/mp2t"
            "mkv" -> "video/x-matroska"
            "webm" -> "video/webm"
            "mov" -> "video/quicktime"
            "mp3" -> "audio/mpeg"
            "m4a" -> "audio/mp4"
            "aac" -> "audio/aac"
            "flac" -> "audio/flac"
            "ogg", "opus" -> "audio/ogg"
            "pdf" -> "application/pdf"
            "srt" -> "application/x-subrip"
            "vtt" -> "text/vtt"
            else -> MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream"
        }
    }

    private fun processMediaStoreQueueAsync() {
        if (isExporting) return
        val qFile = File(filesDir, "adm_mediastore_queue.txt")
        val procFile = File(filesDir, "adm_mediastore_queue.processing")
        if (!procFile.exists()) {
            if (!qFile.exists() || !qFile.renameTo(procFile)) return
        }
        isExporting = true
        Thread {
            try {
                val lines = try {
                    procFile.readLines().map { it.trim() }.filter { it.isNotEmpty() }.distinct()
                } finally {
                    try { procFile.delete() } catch (_: Exception) {}
                }
                @Suppress("DEPRECATION")
                val publicDlDir = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)
                val publicDlPath = publicDlDir?.absolutePath
                val appPrivateRoot = filesDir?.absolutePath
                val exportedOut = File(filesDir, "adm_mediastore_exported.txt")
                for (entry in lines) {
                    val sep = entry.indexOf('|')
                    val dlId = if (sep > 0) entry.substring(0, sep).trim() else ""
                    val path = if (sep > 0) entry.substring(sep + 1).trim() else entry
                    val src = File(path)
                    if (!src.exists() || !src.isFile) {
                        Log.w("ADMStorage", "[storage] skip missing file: $path")
                        continue
                    }
                    val expectedLen = src.length()
                    val ext = src.extension.lowercase()
                    val mime = mimeForExt(ext)
                    val relSub = admSubfolderForExt(ext)
                    val alreadyPublic = publicDlPath != null && src.absolutePath.startsWith(publicDlPath)
                    if (alreadyPublic) {
                        MediaScannerConnection.scanFile(this, arrayOf(src.absolutePath), arrayOf(mime), null)
                        Log.i("ADMStorage", "[storage] scanned public file ${src.name} ($expectedLen B)")
                        continue
                    }
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                        val values = ContentValues().apply {
                            put(MediaStore.Downloads.DISPLAY_NAME, src.name)
                            put(MediaStore.Downloads.MIME_TYPE, mime)
                            put(MediaStore.Downloads.RELATIVE_PATH, relSub)
                            put(MediaStore.Downloads.IS_PENDING, 1)
                        }
                        val uri = contentResolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
                        if (uri != null) {
                            var copiedBytes = 0L
                            try {
                                contentResolver.openOutputStream(uri)?.use { out ->
                                    FileInputStream(src).use { inp ->
                                        copiedBytes = inp.copyTo(out)
                                    }
                                    out.flush()
                                }
                                if (copiedBytes == expectedLen && expectedLen >= 0L) {
                                    values.clear()
                                    values.put(MediaStore.Downloads.IS_PENDING, 0)
                                    contentResolver.update(uri, values, null, null)
                                    var actualDataPath: String? = null
                                    var actualDisplayName: String? = null
                                    try {
                                        contentResolver.query(
                                            uri,
                                            arrayOf(MediaStore.MediaColumns.DATA, MediaStore.MediaColumns.DISPLAY_NAME),
                                            null,
                                            null,
                                            null
                                        )?.use { c ->
                                            if (c.moveToFirst()) {
                                                val dIdx = c.getColumnIndex(MediaStore.MediaColumns.DATA)
                                                if (dIdx >= 0) actualDataPath = c.getString(dIdx)
                                                val nIdx = c.getColumnIndex(MediaStore.MediaColumns.DISPLAY_NAME)
                                                if (nIdx >= 0) actualDisplayName = c.getString(nIdx)
                                            }
                                        }
                                    } catch (_: Exception) {}
                                    val subSuffix = relSub.removePrefix("${Environment.DIRECTORY_DOWNLOADS}/")
                                    val publicDest = when {
                                        !actualDataPath.isNullOrBlank() -> actualDataPath!!
                                        publicDlDir != null && !actualDisplayName.isNullOrBlank() ->
                                            File(File(publicDlDir, subSuffix), actualDisplayName!!).absolutePath
                                        else -> uri.toString()
                                    }
                                    if (!publicDest.startsWith("content://")) {
                                        MediaScannerConnection.scanFile(this, arrayOf(publicDest), arrayOf(mime), null)
                                    }
                                    if (appPrivateRoot != null && src.absolutePath.startsWith(appPrivateRoot)) {
                                        src.delete()
                                    }
                                    if (dlId.isNotEmpty()) {
                                        exportedOut.appendText("$dlId|$publicDest\n")
                                    }
                                    Log.i("ADMStorage", "[storage] exported ${actualDisplayName ?: src.name} -> $publicDest ($copiedBytes B)")
                                } else {
                                    try { contentResolver.delete(uri, null, null) } catch (_: Exception) {}
                                    Log.w("ADMStorage", "[storage] size mismatch for ${src.name}: copied=$copiedBytes expected=$expectedLen")
                                }
                            } catch (e: Exception) {
                                try { contentResolver.delete(uri, null, null) } catch (_: Exception) {}
                                Log.w("ADMStorage", "[storage] export error for ${src.name}: ${e.message}")
                            }
                        } else {
                            Log.w("ADMStorage", "[storage] MediaStore insert returned null for ${src.name}")
                        }
                    } else {
                        MediaScannerConnection.scanFile(this, arrayOf(src.absolutePath), arrayOf(mime), null)
                        Log.i("ADMStorage", "[storage] legacy scan ${src.name} ($expectedLen B)")
                    }
                }
            } catch (e: Exception) {
                Log.w("ADMStorage", "[storage] queue error: ${e.message}")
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
    if std::fs::read_to_string(&svc_path).ok().as_deref() != Some(svc_code) {
        let _ = std::fs::write(&svc_path, svc_code);
    }

    let main_act_path = java_dir.join("MainActivity.kt");
    if main_act_path.exists() {
        let act_code = r##"package com.adm.desktop

import android.content.ActivityNotFoundException
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import android.net.http.SslError
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.View
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.JavascriptInterface
import android.webkit.MimeTypeMap
import android.webkit.SslErrorHandler
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Toast
import androidx.activity.enableEdgeToEdge
import androidx.core.content.FileProvider
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import org.json.JSONObject
import java.io.ByteArrayInputStream
import java.io.File
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLDecoder
import java.net.URLEncoder
import java.util.Collections
import java.util.LinkedHashMap
import java.util.concurrent.Executors
import java.util.zip.GZIPInputStream
import java.util.zip.InflaterInputStream

class MainActivity : TauriActivity() {
  private val tag = "ADMCapture"
  private val captureExecutor = Executors.newSingleThreadExecutor()
  private val sniffExecutor = Executors.newFixedThreadPool(4)
  private val mainHandler = Handler(Looper.getMainLooper())
  @Volatile private var activeWebView: WebView? = null
  private val seenMedia = Collections.synchronizedSet(HashSet<String>())
  private val sniffCache = object : LinkedHashMap<String, Long>(256, 0.75f, true) {
    override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, Long>?): Boolean = size > 500
  }
  private val negativeSegmentPrefixes = object : LinkedHashMap<String, Long>(64, 0.75f, true) {
    override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, Long>?): Boolean = size > 128
  }
  @Volatile private var bridgePort: Int = 0
  @Volatile private var bridgeToken: String = ""
  @Volatile private var shieldsEnabled: Boolean = true
  @Volatile private var incognitoMode: Boolean = false
  @Volatile private var adHosts: Set<String> = emptySet()
  @Volatile private var customDomains: Set<String> = emptySet()
  @Volatile private var allowlist: Set<String> = emptySet()
  @Volatile private var currentPageHost: String = ""
  @Volatile private var lastBridgeLoadMs: Long = 0L
  @Volatile private var manifestCapturedOnPage: Boolean = false
  @Volatile private var currentPageIsLocalUi: Boolean = true
  private var attachAttempts: Int = 0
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
      scheduleAttachCheck()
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

  override fun onResume() {
    super.onResume()
    installCaptureWebViewClient()
  }

  override fun onWindowFocusChanged(hasFocus: Boolean) {
    super.onWindowFocusChanged(hasFocus)
    if (hasFocus) {
      installCaptureWebViewClient()
    }
  }

  override fun onDestroy() {
    try {
      mainHandler.removeCallbacksAndMessages(null)
    } catch (_: Exception) {
    }
    activeWebView = null
    try {
      sniffExecutor.shutdownNow()
    } catch (_: Exception) {
    }
    try {
      captureExecutor.shutdownNow()
    } catch (_: Exception) {
    }
    super.onDestroy()
  }

  private fun scheduleAttachCheck() {
    installCaptureWebViewClient()
    val wv = findWebView(window.decorView)
    if ((wv == null || (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && wv.webViewClient !is AdmCaptureWebViewClient)) && attachAttempts < 30) {
      attachAttempts += 1
      mainHandler.postDelayed({ scheduleAttachCheck() }, 300)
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

  @Synchronized
  private fun loadBridgeInfo(force: Boolean = false): Pair<Int, String>? {
    val now = System.currentTimeMillis()
    if (!force && bridgePort > 0 && bridgeToken.isNotEmpty() && (now - lastBridgeLoadMs) < 1500L) {
      return Pair(bridgePort, bridgeToken)
    }
    val candidates = listOfNotNull(
      filesDir?.let { File(it, "adm_capture_bridge.json") },
      filesDir?.let { File(File(it, packageName), "adm_capture_bridge.json") },
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) dataDir?.let { File(it, "adm_capture_bridge.json") } else null,
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) dataDir?.let { File(File(it, "files"), "adm_capture_bridge.json") } else null,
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
        } catch (e: Exception) {
          Log.w(tag, "[capture] bridge parse error (${f.absolutePath}): ${e.message}")
        }
      }
    }
    if (bridgePort > 0 && bridgeToken.isNotEmpty()) {
      return Pair(bridgePort, bridgeToken)
    }
    Log.w(tag, "[capture] bridge info missing; checked=${candidates.joinToString { "${it.absolutePath}:${it.exists()}" }}")
    return null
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

  private fun shortUrl(url: String): String {
    return try {
      val u = URL(url)
      val p = if (u.path.length > 64) u.path.substring(0, 64) + "..." else u.path
      "${u.host}$p"
    } catch (_: Exception) {
      if (url.length > 80) url.substring(0, 80) + "..." else url
    }
  }

  private val mediaExtRegex = Regex("\\.(m3u8|mpd|ism/manifest|f4m|mp4|m4v|webm|mkv|mov|avi|flv|3gp|mp3|m4a|aac|flac|wav|ogg|opus|vtt|srt|ass|ssa|pdf|doc|docx|ppt|pptx|xls|xlsx|epub|zip|rar|7z|tar\\.gz|tgz|iso|exe|msi|apk|torrent)(\\?|$)")
  private val ignoreAssetRegex = Regex("\\.(css|woff2?|ttf|eot|otf|svg|ico|gif|wasm)(\\?|$)")
  private val tsSegmentRegex = Regex("\\.(ts|m4s|m4f)(\\?|$)")
  private val ignoreProbeRegex = Regex("\\.(css|woff2?|ttf|eot|otf|svg|ico|gif|wasm|ts|m4s|m4f)(\\?|$)")
  private val previewAdRegex = Regex("(preview|thumb|thumbnail|teaser|ad_clip|vast|vmap)")
  private val disguisedExtRegex = Regex("\\.(txt|bin|js|json|png|jpe?g|html?|php|aspx?)(\\?|$)")
  private val hlsResRegex = Regex("RESOLUTION=\\d+x(\\d+)", RegexOption.IGNORE_CASE)

  private fun hasMediaExtension(url: String): Boolean {
    val low = url.lowercase()
    return mediaExtRegex.containsMatchIn(low) ||
      low.contains("/videoplayback") ||
      low.contains("/api/timedtext") ||
      low.contains("mime=video") ||
      low.contains("mime%3dvideo") ||
      low.contains("mime=audio") ||
      low.contains("mime%3daudio") ||
      low.contains(".m3u8") ||
      low.contains(".mpd")
  }

  private fun looksLikeMediaUrl(url: String): Boolean {
    val low = url.lowercase()
    if (!low.startsWith("http://") && !low.startsWith("https://")) return false
    if (low.contains("127.0.0.1") || low.contains("tauri.localhost")) return false
    if (ignoreAssetRegex.containsMatchIn(low)) return false
    if (tsSegmentRegex.containsMatchIn(low)) {
      if (manifestCapturedOnPage) return false
      return !low.contains("seg") && !low.contains("chunk") && !low.contains("frag")
    }
    if (previewAdRegex.containsMatchIn(low)) return false
    if (hasMediaExtension(low)) return true
    try {
      val parsed = Uri.parse(url)
      for (key in parsed.queryParameterNames) {
        if (key.lowercase() in setOf("url", "file", "src", "stream", "link")) {
          val rawVal = parsed.getQueryParameter(key) ?: continue
          val decoded = try { URLDecoder.decode(rawVal, "UTF-8") } catch (_: Exception) { rawVal }
          if (hasMediaExtension(decoded)) return true
        }
      }
    } catch (_: Exception) {
    }
    return false
  }

  private fun isExtensionlessProbeCandidate(url: String, accept: String?): Boolean {
    val low = url.lowercase()
    if (!low.startsWith("http://") && !low.startsWith("https://")) return false
    if (low.contains("127.0.0.1") || low.contains("tauri.localhost")) return false
    if (isAdUrl(url)) return false
    if (ignoreProbeRegex.containsMatchIn(low)) return false
    if (previewAdRegex.containsMatchIn(low)) return false
    val acc = accept?.lowercase() ?: ""
    if (acc.contains("video/") || acc.contains("audio/") || acc.contains("mpegurl") || acc.contains("dash+xml")) return true
    val hasStreamHint = low.contains("m3u8") ||
      low.contains("mpd") ||
      low.contains("mp4") ||
      low.contains("webm") ||
      low.contains("playlist") ||
      low.contains("master") ||
      low.contains("manifest") ||
      low.contains("chunklist") ||
      low.contains("hls") ||
      low.contains("dash") ||
      low.contains("stream") ||
      low.contains("video") ||
      low.contains("media") ||
      low.contains("vod") ||
      low.contains("play") ||
      low.contains("source") ||
      low.contains("proxy") ||
      low.contains("worker") ||
      low.contains("videoplayback") ||
      low.contains("/index")
    if (!hasStreamHint) return false
    // Allow extensionless OR disguised extensions (.txt, .bin, .js, .json, .png, .jpg, .html) when streaming hints exist
    val pathPart = low.substringBefore('?')
    val lastSeg = pathPart.substringAfterLast('/')
    if (!lastSeg.contains('.')) return true
    return disguisedExtRegex.containsMatchIn(pathPart)
  }

  private fun extractBestHlsQuality(body: String): String? {
    var bestH = 0
    val m = hlsResRegex.findAll(body)
    for (hit in m) {
      val h = hit.groupValues.getOrNull(1)?.toIntOrNull() ?: 0
      if (h > bestH) bestH = h
    }
    return if (bestH > 0) "${bestH}p" else null
  }

  private fun parseContentRangeTotal(cr: String?): Long? {
    if (cr.isNullOrEmpty()) return null
    val slash = cr.lastIndexOf('/')
    if (slash < 0 || slash + 1 >= cr.length) return null
    val tail = cr.substring(slash + 1).trim()
    if (tail == "*") return null
    return tail.toLongOrNull()
  }

  private fun sendToBridge(
    url: String,
    referer: String?,
    origin: String?,
    ua: String?,
    cookie: String?,
    ct: String? = null,
    sizeBytes: Long? = null,
    quality: String? = null
  ) {
    val info = loadBridgeInfo()
    if (info == null) {
      Log.w(tag, "[capture] forward error: bridge info unavailable for ${shortUrl(url)}")
      return
    }
    var conn: HttpURLConnection? = null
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
      if (sizeBytes != null && sizeBytes > 0) sb.append("&size=").append(sizeBytes)
      if (!quality.isNullOrEmpty()) sb.append("&quality=").append(URLEncoder.encode(quality, "UTF-8"))
      conn = (URL(sb.toString()).openConnection() as HttpURLConnection).apply {
        connectTimeout = 2000
        readTimeout = 2000
        requestMethod = "GET"
      }
      val code = conn.responseCode
      val respBody = try {
        (if (code in 200..299) conn.inputStream else conn.errorStream)?.bufferedReader()?.use { it.readText() }?.take(120) ?: ""
      } catch (_: Exception) {
        ""
      }
      Log.i(tag, "[capture] bridge response status=$code body=${if (respBody.isEmpty()) "-" else respBody} (${shortUrl(url)}) ct=${ct ?: "-"}")
      if (code in 200..299) {
        pushCapturedListToWebView()
      }
    } catch (t: Throwable) {
      Log.w(tag, "[capture] forward error: ${t.javaClass.simpleName}: ${t.message} (${shortUrl(url)})")
    } finally {
      try { conn?.disconnect() } catch (_: Exception) {}
    }
  }

  private fun fetchCapturedListJson(): String {
    val info = loadBridgeInfo() ?: return "[]"
    var conn: HttpURLConnection? = null
    return try {
      val listUrl = "http://127.0.0.1:${info.first}/list?token=${URLEncoder.encode(info.second, "UTF-8")}"
      conn = (URL(listUrl).openConnection() as HttpURLConnection).apply {
        connectTimeout = 1500
        readTimeout = 1500
        requestMethod = "GET"
      }
      if (conn.responseCode in 200..299) {
        conn.inputStream?.bufferedReader()?.use { it.readText() }?.takeIf { it.trimStart().startsWith("[") } ?: "[]"
      } else {
        "[]"
      }
    } catch (_: Throwable) {
      "[]"
    } finally {
      try { conn?.disconnect() } catch (_: Exception) {}
    }
  }

  private fun pushCapturedListToWebView() {
    val wv = activeWebView ?: return
    val json = fetchCapturedListJson()
    val quoted = JSONObject.quote(json)
    mainHandler.post {
      try {
        wv.evaluateJavascript(
          "try{if(window.__admReceiveCapturedList){window.__admReceiveCapturedList(JSON.parse($quoted));}}catch(_){}",
          null
        )
      } catch (_: Throwable) {
      }
    }
  }

  private fun clearBridgeCaptured() {
    val info = loadBridgeInfo() ?: return
    var conn: HttpURLConnection? = null
    try {
      val clearUrl = "http://127.0.0.1:${info.first}/clear?token=${URLEncoder.encode(info.second, "UTF-8")}"
      conn = (URL(clearUrl).openConnection() as HttpURLConnection).apply {
        connectTimeout = 1500
        readTimeout = 1500
        requestMethod = "GET"
      }
      conn.responseCode
    } catch (_: Throwable) {
    } finally {
      try { conn?.disconnect() } catch (_: Exception) {}
    }
  }

  inner class AdmJsBridge {
    @JavascriptInterface
    fun getCapturedListJson(): String {
      return fetchCapturedListJson()
    }

    @JavascriptInterface
    fun clearCaptured() {
      synchronized(seenMedia) { seenMedia.clear() }
      synchronized(sniffCache) { sniffCache.clear() }
      synchronized(negativeSegmentPrefixes) { negativeSegmentPrefixes.clear() }
      captureExecutor.execute { clearBridgeCaptured() }
    }

    @JavascriptInterface
    fun reportShieldBlocked() {
      this@MainActivity.reportShieldBlocked()
    }

    @JavascriptInterface
    fun reportCaptured(
      url: String,
      referer: String?,
      origin: String?,
      ua: String?,
      cookie: String?,
      ct: String?
    ) {
      captureExecutor.execute {
        try {
          sendToBridge(url, referer, origin, ua, cookie, ct?.takeIf { it.isNotEmpty() })
        } catch (t: Throwable) {
          Log.w(tag, "[capture] forward error (js): ${t.javaClass.simpleName}: ${t.message}")
        }
      }
    }

    @JavascriptInterface
    fun triggerDownload(
      url: String,
      filename: String?,
      referer: String?,
      origin: String?,
      ua: String?,
      cookie: String?,
      reqId: String?
    ): Boolean {
      val trimmedUrl = url.trim()
      val lowUrl = trimmedUrl.lowercase()
      if (!lowUrl.startsWith("http://") && !lowUrl.startsWith("https://") && !lowUrl.startsWith("magnet:")) {
        Log.w(tag, "[capture] rejected unsupported triggerDownload scheme: ${shortUrl(trimmedUrl)}")
        return false
      }
      val info = loadBridgeInfo() ?: return false
      captureExecutor.execute {
        var conn: HttpURLConnection? = null
        var ok = false
        try {
          val sb = StringBuilder("http://127.0.0.1:")
            .append(info.first)
            .append("/capture?token=")
            .append(URLEncoder.encode(info.second, "UTF-8"))
            .append("&dl=1&url=")
            .append(URLEncoder.encode(trimmedUrl, "UTF-8"))
          if (!filename.isNullOrEmpty()) sb.append("&name=").append(URLEncoder.encode(filename, "UTF-8"))
          if (!referer.isNullOrEmpty()) sb.append("&ref=").append(URLEncoder.encode(referer, "UTF-8"))
          if (!origin.isNullOrEmpty()) sb.append("&origin=").append(URLEncoder.encode(origin, "UTF-8"))
          if (!ua.isNullOrEmpty()) sb.append("&ua=").append(URLEncoder.encode(ua, "UTF-8"))
          if (!cookie.isNullOrEmpty() && cookie.length <= 2048) sb.append("&cookie=").append(URLEncoder.encode(cookie, "UTF-8"))
          conn = (URL(sb.toString()).openConnection() as HttpURLConnection).apply {
            connectTimeout = 2000
            readTimeout = 2000
            requestMethod = "GET"
          }
          val code = conn.responseCode
          ok = code in 200..299
          Log.i(tag, "[capture] native dl trigger status=$code (${shortUrl(trimmedUrl)})")
        } catch (t: Throwable) {
          Log.w(tag, "[capture] native dl trigger error: ${t.javaClass.simpleName}: ${t.message}")
        } finally {
          try { conn?.disconnect() } catch (_: Exception) {}
          if (!reqId.isNullOrEmpty()) {
            val wv = activeWebView
            val qId = JSONObject.quote(reqId)
            mainHandler.post {
              try {
                wv?.evaluateJavascript(
                  "try{if(window.__admOnDlResult){window.__admOnDlResult($qId,$ok);}}catch(_){}",
                  null
                )
              } catch (_: Throwable) {
              }
            }
          }
        }
      }
      return true
    }

    @JavascriptInterface
    fun logPillCount(count: Int) {
      Log.i(tag, "[capture] pill updated count=$count")
    }

    @JavascriptInterface
    fun openFile(pathOrUri: String): Boolean {
      if (!currentPageIsLocalUi) {
        Log.w(tag, "[security] blocked openFile from untrusted web origin")
        return false
      }
      return openCompletedFile(pathOrUri)
    }

    @JavascriptInterface
    fun setDesktopMode(enabled: Boolean) {
      if (!currentPageIsLocalUi) {
        Log.w(tag, "[security] blocked setDesktopMode from untrusted web origin")
        return
      }
      mainHandler.post {
        val wv = activeWebView ?: findWebView(window.decorView) ?: return@post
        try {
          val settings = wv.settings
          if (enabled) {
            settings.userAgentString = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"
            settings.useWideViewPort = true
            settings.loadWithOverviewMode = true
          } else {
            settings.userAgentString = WebSettings.getDefaultUserAgent(this@MainActivity)
            settings.useWideViewPort = false
            settings.loadWithOverviewMode = false
          }
          wv.reload()
          Log.i(tag, "[browser] desktopMode=$enabled")
        } catch (t: Throwable) {
          Log.w(tag, "[browser] setDesktopMode error: ${t.message}")
        }
      }
    }
  }

  private fun openCompletedFile(pathOrUri: String): Boolean {
    val trimmed = pathOrUri.trim()
    if (trimmed.isEmpty()) return false
    return try {
      val uri: Uri
      val mime: String
      if (trimmed.startsWith("content://")) {
        uri = Uri.parse(trimmed)
        mime = contentResolver.getType(uri) ?: "*/*"
      } else {
        val file = File(trimmed)
        if (!file.exists()) {
          mainHandler.post {
            Toast.makeText(this, "File not found: ${file.name}", Toast.LENGTH_SHORT).show()
          }
          return false
        }
        val ext = file.extension.lowercase()
        mime = when (ext) {
          "mp4", "m4v" -> "video/mp4"
          "ts" -> "video/mp2t"
          "mkv" -> "video/x-matroska"
          "webm" -> "video/webm"
          "mov" -> "video/quicktime"
          "mp3" -> "audio/mpeg"
          "m4a" -> "audio/mp4"
          "aac" -> "audio/aac"
          "flac" -> "audio/flac"
          "pdf" -> "application/pdf"
          "srt" -> "application/x-subrip"
          "vtt" -> "text/vtt"
          else -> MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "*/*"
        }
        uri = FileProvider.getUriForFile(this, "${packageName}.fileprovider", file)
      }
      val viewIntent = Intent(Intent.ACTION_VIEW).apply {
        setDataAndType(uri, mime)
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
      }
      mainHandler.post {
        try {
          startActivity(viewIntent)
        } catch (_: ActivityNotFoundException) {
          Toast.makeText(this, "No app installed to open this file type ($mime)", Toast.LENGTH_SHORT).show()
        } catch (e: Exception) {
          Toast.makeText(this, "Cannot open file: ${e.message}", Toast.LENGTH_SHORT).show()
        }
      }
      true
    } catch (e: Exception) {
      Log.w("ADMStorage", "[storage] openFile failed for $trimmed: ${e.message}")
      mainHandler.post {
        Toast.makeText(this, "Cannot open file: ${e.message}", Toast.LENGTH_SHORT).show()
      }
      false
    }
  }

  private fun readStreamUpTo(inp: InputStream?, maxBytes: Int): ByteArray {
    if (inp == null) return ByteArray(0)
    val buf = ByteArray(maxBytes)
    var readTotal = 0
    try {
      while (readTotal < buf.size) {
        val n = inp.read(buf, readTotal, buf.size - readTotal)
        if (n <= 0) break
        readTotal += n
      }
    } catch (_: Exception) {
    }
    return if (readTotal == buf.size) buf else buf.copyOf(readTotal)
  }

  private fun readSniffBody(conn: HttpURLConnection, ce: String): ByteArray {
    val raw = try { conn.inputStream?.use { readStreamUpTo(it, 4096) } ?: ByteArray(0) } catch (_: Exception) { ByteArray(0) }
    if (raw.isEmpty()) return raw
    val isGzipMagic = raw.size >= 2 && raw[0] == 0x1f.toByte() && raw[1] == 0x8b.toByte()
    if (ce.contains("gzip") || isGzipMagic) {
      return try {
        GZIPInputStream(ByteArrayInputStream(raw)).use { readStreamUpTo(it, 4096) }
      } catch (_: Exception) {
        raw
      }
    }
    if (ce.contains("deflate")) {
      return try {
        InflaterInputStream(ByteArrayInputStream(raw)).use { readStreamUpTo(it, 4096) }
      } catch (_: Exception) {
        raw
      }
    }
    return raw
  }

  private fun formatHeadPreview(bytes: ByteArray): String {
    val limit = minOf(bytes.size, 16)
    if (limit == 0) return "-"
    val sb = StringBuilder(limit * 2)
    for (i in 0 until limit) {
      val b = bytes[i].toInt() and 0xFF
      if (b in 0x20..0x7E && b != 0x5C) {
        sb.append(b.toChar())
      } else {
        sb.append(String.format("\\x%02x", b))
      }
    }
    return sb.toString()
  }

  private fun openSniffConnection(
    url: String,
    useRange: Boolean,
    referer: String?,
    origin: String?,
    ua: String?,
    cookie: String?
  ): HttpURLConnection {
    return (URL(url).openConnection() as HttpURLConnection).apply {
      requestMethod = "GET"
      instanceFollowRedirects = true
      connectTimeout = 2500
      readTimeout = 2500
      setRequestProperty("Accept-Encoding", "identity")
      if (useRange) setRequestProperty("Range", "bytes=0-2047")
      if (!referer.isNullOrEmpty()) setRequestProperty("Referer", referer)
      if (!origin.isNullOrEmpty()) setRequestProperty("Origin", origin)
      if (!ua.isNullOrEmpty()) setRequestProperty("User-Agent", ua)
      if (!cookie.isNullOrEmpty()) setRequestProperty("Cookie", cookie)
    }
  }

  private fun recordNegativeSegmentIfNeeded(lowUrl: String) {
    val idx = lowUrl.indexOf("/segment")
    if (idx >= 0) {
      val prefix = lowUrl.substring(0, idx + 8)
      synchronized(negativeSegmentPrefixes) {
        negativeSegmentPrefixes[prefix] = System.currentTimeMillis()
      }
    }
  }

  private fun forwardMediaUrl(
    url: String,
    isMainFrame: Boolean,
    referer: String?,
    origin: String?,
    ua: String?,
    cookie: String?,
    accept: String?
  ) {
    val direct = looksLikeMediaUrl(url)
    val probe = !direct && isExtensionlessProbeCandidate(url, accept)
    if (!direct && !probe) return
    val lowUrl = url.lowercase()
    val now = System.currentTimeMillis()
    if (!direct) {
      val segIdx = lowUrl.indexOf("/segment")
      if (segIdx >= 0) {
        val prefix = lowUrl.substring(0, segIdx + 8)
        synchronized(negativeSegmentPrefixes) {
          val ts = negativeSegmentPrefixes[prefix]
          if (ts != null && (now - ts) < 60_000L) return
        }
      }
      synchronized(sniffCache) {
        val ts = sniffCache[url]
        if (ts != null && (now - ts) < 60_000L) return
        sniffCache[url] = now
      }
    }
    synchronized(seenMedia) {
      if (seenMedia.contains(url)) return
      if (seenMedia.size > 500) seenMedia.clear()
      seenMedia.add(url)
    }
    Log.i(tag, "[capture] candidate matched (${if (direct) "ext" else "sniff"}) mainFrame=$isMainFrame ${shortUrl(url)}")
    if (direct) {
      if (lowUrl.contains(".m3u8") || lowUrl.contains(".mpd")) {
        manifestCapturedOnPage = true
      }
      captureExecutor.execute {
        try {
          sendToBridge(url, referer, origin, ua, cookie)
        } catch (t: Throwable) {
          Log.w(tag, "[capture] forward error (direct): ${t.javaClass.simpleName}: ${t.message} (${shortUrl(url)})")
        }
      }
      return
    }
    sniffExecutor.execute {
      var conn: HttpURLConnection? = null
      val hasExplicitMediaHint = lowUrl.contains(".m3u8") || lowUrl.contains(".mpd") || lowUrl.contains(".mp4")
      try {
        conn = openSniffConnection(url, true, referer, origin, ua, cookie)
        var status = conn.responseCode
        if (status !in 200..299) {
          recordNegativeSegmentIfNeeded(lowUrl)
          if (hasExplicitMediaHint) {
            Log.i(tag, "[capture] sniff status=$status, forwarding explicit media fallback ${shortUrl(url)}")
            sendToBridge(url, referer, origin, ua, cookie)
          } else {
            Log.i(tag, "[capture] sniff drop status=$status ${shortUrl(url)}")
          }
          return@execute
        }
        var ct = (conn.contentType ?: "").lowercase()
        var ce = (conn.contentEncoding ?: "").lowercase()
        var totalSize = parseContentRangeTotal(conn.getHeaderField("Content-Range"))
          ?: conn.getHeaderField("Content-Length")?.toLongOrNull()
        var bodyBytes = readSniffBody(conn, ce)
        if (status == 206 && (ce.contains("gzip") || ce.contains("deflate")) && bodyBytes.isEmpty()) {
          try { conn.disconnect() } catch (_: Exception) {}
          conn = openSniffConnection(url, false, referer, origin, ua, cookie)
          status = conn.responseCode
          if (status in 200..299) {
            ct = (conn.contentType ?: "").lowercase()
            ce = (conn.contentEncoding ?: "").lowercase()
            totalSize = conn.getHeaderField("Content-Length")?.toLongOrNull() ?: totalSize
            bodyBytes = readSniffBody(conn, ce)
          }
        }
        val readTotal = bodyBytes.size
        val headText = if (readTotal > 0) String(bodyBytes, 0, readTotal, Charsets.UTF_8) else ""
        val trimmedHead = headText.trimStart('\uFEFF', ' ', '\t', '\r', '\n')
        val isHls = ct.contains("mpegurl") || ct.contains("x-mpegurl") || ct.contains("vnd.apple.mpegurl") || trimmedHead.startsWith("#EXTM3U") || lowUrl.contains(".m3u8")
        val isDash = ct.contains("dash+xml") || trimmedHead.startsWith("<MPD") || trimmedHead.contains("<MPD") || lowUrl.contains(".mpd")
        val isVideo = ct.startsWith("video/")
        val isAudio = ct.startsWith("audio/")
        val isPdf = ct.contains("application/pdf")
        val extraOctetDiag = if (ct.contains("octet-stream") && !isHls && !isDash) {
          " head16=${formatHeadPreview(bodyBytes)}"
        } else {
          ""
        }
        Log.i(tag, "[capture] sniff result status=$status ct=${if (ct.isEmpty()) "-" else ct} ce=${if (ce.isEmpty()) "-" else ce} bytes=$readTotal hls=$isHls dash=$isDash$extraOctetDiag ${shortUrl(url)}")

        if (isVideo && !isHls && !isDash && !lowUrl.contains(".m3u8") && !lowUrl.contains(".mpd") && totalSize != null && totalSize in 1 until 100_000L) {
          Log.i(tag, "[capture] sniff skip reason=small_direct_video status=$status ct=$ct size=$totalSize ${shortUrl(url)}")
          return@execute
        }

        if (isHls || isDash || isVideo || isAudio || isPdf) {
          if (isHls || isDash) manifestCapturedOnPage = true
          val effectiveCt = when {
            isHls && !ct.contains("mpegurl") -> "application/vnd.apple.mpegurl"
            isDash && !ct.contains("dash+xml") -> "application/dash+xml"
            else -> ct
          }
          val quality = if (isHls) extractBestHlsQuality(headText) else null
          Log.i(tag, "[capture] sniff hit ct=$effectiveCt size=${totalSize ?: -1} q=${quality ?: "-"} ${shortUrl(url)}")
          sendToBridge(url, referer, origin, ua, cookie, effectiveCt, totalSize, quality)
        } else {
          recordNegativeSegmentIfNeeded(lowUrl)
          if (status == 206 || isVideo) {
            Log.i(tag, "[capture] sniff skip reason=unmatched_206_or_video status=$status ct=${if (ct.isEmpty()) "-" else ct} bytes=$readTotal ${shortUrl(url)}")
          } else {
            Log.i(tag, "[capture] sniff drop non-media ct=${if (ct.isEmpty()) "-" else ct} bytes=$readTotal ${shortUrl(url)}")
          }
        }
      } catch (t: Throwable) {
        recordNegativeSegmentIfNeeded(lowUrl)
        if (hasExplicitMediaHint) {
          Log.i(tag, "[capture] sniff error=${t.javaClass.simpleName}: ${t.message}, forwarding explicit media fallback ${shortUrl(url)}")
          sendToBridge(url, referer, origin, ua, cookie)
        } else {
          Log.i(tag, "[capture] sniff drop error=${t.javaClass.simpleName}: ${t.message} ${shortUrl(url)}")
        }
      } finally {
        try { conn?.disconnect() } catch (_: Exception) {}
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

  private inner class AdmCaptureWebViewClient(private val orig: WebViewClient) : WebViewClient() {
    override fun shouldInterceptRequest(view: WebView?, request: WebResourceRequest?): WebResourceResponse? {
      if (request != null) {
        val u = request.url?.toString() ?: ""
        val low = u.lowercase()
        if (low.startsWith("http://") || low.startsWith("https://")) {
          if (!request.isForMainFrame && isAdUrl(u)) {
            reportShieldBlocked()
            return WebResourceResponse("text/plain", "utf-8", ByteArrayInputStream(ByteArray(0)))
          }
          val hdrs = request.requestHeaders
          val reqCookie = hdrs?.get("Cookie") ?: try { CookieManager.getInstance()?.getCookie(u) } catch (_: Exception) { null }
          forwardMediaUrl(
            u,
            request.isForMainFrame,
            hdrs?.get("Referer"),
            hdrs?.get("Origin"),
            hdrs?.get("User-Agent"),
            reqCookie,
            hdrs?.get("Accept")
          )
        }
      }
      return orig.shouldInterceptRequest(view, request)
    }

    private fun handleOverrideUrl(view: WebView?, u: String?, isRedirect: Boolean): Boolean {
      if (u.isNullOrBlank()) return false
      val low = u.trim().lowercase()
      if (low.startsWith("magnet:") || low.endsWith(".torrent") || low.contains(".torrent?") || low.contains(".torrent#")) {
        val pageUrl = try { view?.url } catch (_: Exception) { null }
        val added = AdmJsBridge().triggerDownload(u.trim(), null, pageUrl, null, null, null, null)
        mainHandler.post {
          try {
            val msg = if (added) "Added torrent to ADM" else "ADM bridge not ready — try again"
            android.widget.Toast.makeText(this@MainActivity, msg, android.widget.Toast.LENGTH_SHORT).show()
          } catch (_: Exception) {}
        }
        return true
      }
      if ((low.startsWith("http://") || low.startsWith("https://")) && isAdUrl(u)) {
        reportShieldBlocked()
        Log.i(tag, "[shield] blocked ad redirect (${shortUrl(u)}) isRedirect=$isRedirect")
        return true
      }
      return false
    }

    override fun shouldOverrideUrlLoading(view: WebView?, request: WebResourceRequest?): Boolean {
      val u = request?.url?.toString()
      val isRedirect = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) request?.isRedirect == true else false
      if (handleOverrideUrl(view, u, isRedirect)) return true
      return orig.shouldOverrideUrlLoading(view, request)
    }

    @Suppress("DEPRECATION")
    override fun shouldOverrideUrlLoading(view: WebView?, url: String?): Boolean {
      if (handleOverrideUrl(view, url, false)) return true
      return orig.shouldOverrideUrlLoading(view, url)
    }

    override fun onPageStarted(view: WebView?, url: String?, favicon: Bitmap?) {
      captureExecutor.execute { loadBridgeInfo(true) }
      manifestCapturedOnPage = false
      synchronized(seenMedia) { seenMedia.clear() }
      synchronized(sniffCache) { sniffCache.clear() }
      synchronized(negativeSegmentPrefixes) { negativeSegmentPrefixes.clear() }
      if (url != null && (url.startsWith("http://") || url.startsWith("https://"))) {
        captureExecutor.execute { clearBridgeCaptured() }
      }
      try {
        if (url != null && (url.startsWith("http://") || url.startsWith("https://"))) {
          currentPageHost = URL(url).host.lowercase()
        }
      } catch (_: Exception) {
      }
      applyIncognitoMode(view)
      try {
        val low = (url ?: "").lowercase()
        val isLocalUi = low.isEmpty() ||
          low.startsWith("http://tauri.localhost") ||
          low.startsWith("https://tauri.localhost") ||
          low.startsWith("http://127.0.0.1") ||
          low.startsWith("http://localhost") ||
          low.startsWith("file://")
        currentPageIsLocalUi = isLocalUi
        view?.settings?.apply {
          setSupportZoom(!isLocalUi)
          builtInZoomControls = !isLocalUi
          displayZoomControls = false
        }
      } catch (_: Exception) {}
      orig.onPageStarted(view, url, favicon)
    }

    override fun onPageFinished(view: WebView?, url: String?) {
      orig.onPageFinished(view, url)
      if (view != null) {
        activeWebView = view
        captureExecutor.execute { pushCapturedListToWebView() }
      }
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

  private fun installCaptureWebViewClient() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
    captureExecutor.execute { loadBridgeInfo(true) }
    val wv = findWebView(window.decorView) ?: return
    activeWebView = wv
    val orig = wv.webViewClient
    if (orig is AdmCaptureWebViewClient) return
    try {
      wv.addJavascriptInterface(AdmJsBridge(), "AdmBridge")
    } catch (_: Throwable) {
    }
    wv.webViewClient = AdmCaptureWebViewClient(orig)
    Log.i(tag, "[capture] shouldInterceptRequest + AdmBridge attached to WebView (${wv.javaClass.simpleName})")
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
"##;
        if std::fs::read_to_string(&main_act_path).ok().as_deref() != Some(act_code) {
            let _ = std::fs::write(&main_act_path, act_code);
        }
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
