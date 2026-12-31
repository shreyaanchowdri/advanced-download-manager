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
    private val ioExecutor = java.util.concurrent.Executors.newSingleThreadExecutor()
    private val mediaExecutor = java.util.concurrent.Executors.newSingleThreadExecutor()
    private val tickPending = java.util.concurrent.atomic.AtomicBoolean(false)
    private val exporting = java.util.concurrent.atomic.AtomicBoolean(false)
    private var wakeLock: PowerManager.WakeLock? = null
    private val channelId = "adm_downloads"
    private val completedChannelId = "adm_completed"
    private val notifId = 1001
    private var idleTicks = 0
    private val notifiedCompleted = LinkedHashSet<String>()
    private var networkCallback: ConnectivityManager.NetworkCallback? = null
    private val networkLock = Any()
    private val activeNetworks = HashSet<android.net.Network>()
    @Volatile private var lastWifiState: String? = null
    @Volatile private var lastNetworkOnline: String? = null
    @Volatile private var lastActiveNotifKey: String? = null
    @Volatile private var isForeground = true

    private data class CompletedEvent(val id: String, val title: String, val text: String)
    private data class NotifyStatus(
        val present: Boolean,
        val active: Int,
        val title: String,
        val text: String,
        val bgEnabled: Boolean,
        val liveNotifs: Boolean,
        val doneNotifs: Boolean,
        val completedEvents: List<CompletedEvent>
    )

    private val ticker = object : Runnable {
        override fun run() {
            if (isStopped) return
            scheduleTick()
            processMediaStoreQueueAsync()
            handler.postDelayed(this, 1000)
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
        try {
            ioExecutor.execute {
                lastWifiState = readIpcText("adm_wifi_state.txt")?.trim()
                lastNetworkOnline = readIpcText("adm_network_online.txt")?.trim()
            }
        } catch (_: Exception) {
        }
        registerNetworkWatcher()
        scheduleTick()
        processMediaStoreQueueAsync()
        handler.postDelayed(ticker, 1000)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        idleTicks = 0
        isStopped = false
        scheduleTick()
        processMediaStoreQueueAsync()
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        isStopped = true
        handler.removeCallbacksAndMessages(null)
        unregisterNetworkWatcher()
        releaseWakeLock()
        try { ioExecutor.shutdownNow() } catch (_: Exception) {}
        try { mediaExecutor.shutdownNow() } catch (_: Exception) {}
        super.onDestroy()
    }

    private fun registerNetworkWatcher() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.N) return
        try {
            val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager ?: return
            val cb = object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: android.net.Network) {
                    synchronized(networkLock) { activeNetworks.add(network) }
                    notifyNetworkChanged()
                }
                override fun onCapabilitiesChanged(network: android.net.Network, caps: NetworkCapabilities) {
                    synchronized(networkLock) { activeNetworks.add(network) }
                    notifyNetworkChanged()
                }
                override fun onLost(network: android.net.Network) {
                    val online = synchronized(networkLock) {
                        activeNetworks.remove(network)
                        activeNetworks.isNotEmpty()
                    }
                    scheduleOnlineWrite(online)
                    scheduleWifiWrite()
                }
            }
            cm.registerDefaultNetworkCallback(cb)
            networkCallback = cb
            try {
                cm.activeNetwork?.let { synchronized(networkLock) { activeNetworks.add(it) } }
            } catch (_: Exception) {
            }
        } catch (_: Exception) {
        }
    }

    private fun notifyNetworkChanged() {
        val online = synchronized(networkLock) { activeNetworks.isNotEmpty() }
        scheduleOnlineWrite(online)
        scheduleWifiWrite()
    }

    private fun scheduleOnlineWrite(online: Boolean) {
        val value = if (online) "online" else "offline"
        try {
            ioExecutor.execute { writeStateIfChanged("adm_network_online.txt", value, false) }
        } catch (_: Exception) {
        }
    }

    private fun scheduleWifiWrite() {
        try {
            ioExecutor.execute { refreshWifiStateNow() }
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

    // Canonical IPC directory: Tauri's Android app_data_dir resolves to
    // Context.getDataDir() (applicationInfo.dataDir). Rust reads/writes all adm_*
    // IPC files there; filesDir is only a legacy read fallback.
    private fun canonicalDataDir(): File {
        val root = try { applicationInfo.dataDir } catch (_: Exception) { null }
        if (!root.isNullOrEmpty()) return File(root)
        return try { filesDir?.parentFile ?: filesDir } catch (_: Exception) { File("/data/data/$packageName") }
    }

    private fun canonicalFile(name: String): File = File(canonicalDataDir(), name)

    private fun legacyFile(name: String): File? {
        return try {
            val fd = filesDir ?: return null
            if (fd.absolutePath == canonicalDataDir().absolutePath) null else File(fd, name)
        } catch (_: Exception) {
            null
        }
    }

    private fun readIpcText(name: String): String? {
        val candidates = listOfNotNull(canonicalFile(name), legacyFile(name))
        for (f in candidates) {
            try {
                if (f.exists() && f.isFile) return f.readText()
            } catch (_: Exception) {
            }
        }
        return null
    }

    private fun writeStateIfChanged(name: String, value: String, wifi: Boolean) {
        val last = if (wifi) lastWifiState else lastNetworkOnline
        val target = canonicalFile(name)
        if (last == value && target.exists()) return
        try {
            target.parentFile?.mkdirs()
            val tmp = File(target.parentFile, "${target.name}.tmp")
            tmp.writeText(value)
            if (!tmp.renameTo(target)) {
                target.writeText(value)
                try { tmp.delete() } catch (_: Exception) {}
            }
            if (wifi) lastWifiState = value else lastNetworkOnline = value
        } catch (_: Exception) {
        }
    }

    private fun computeWifiState(): String {
        var state = "metered"
        try {
            val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
            if (cm != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
                val net = cm.activeNetwork
                val caps = if (net != null) cm.getNetworkCapabilities(net) else null
                val onWifi = caps?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true ||
                    caps?.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) == true
                if (onWifi) {
                    state = "wifi"
                } else if (caps?.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) == true) {
                    // 4G/5G without Wi-Fi/Ethernet counts as Cellular usage.
                    state = "metered"
                } else {
                    state = "metered"
                }
            } else if (cm != null) {
                @Suppress("DEPRECATION")
                val info = cm.activeNetworkInfo
                val onWifi = info != null && info.isConnected &&
                    (info.type == ConnectivityManager.TYPE_WIFI || info.type == ConnectivityManager.TYPE_ETHERNET)
                state = if (onWifi) "wifi" else "metered"
            }
        } catch (_: Exception) {
        }
        return state
    }

    private fun refreshWifiStateNow() {
        writeStateIfChanged("adm_wifi_state.txt", computeWifiState(), true)
    }

    private fun readNotifyStatus(): NotifyStatus? {
        val raw = readIpcText("adm_notify_status.json")
        if (raw == null) {
            return NotifyStatus(false, 0, "ADM Downloads", "", true, true, true, emptyList())
        }
        return try {
            val obj = JSONObject(raw)
            val events = ArrayList<CompletedEvent>()
            val arr = obj.optJSONArray("completedEvents")
            if (arr != null) {
                for (i in 0 until arr.length()) {
                    val ev = arr.optJSONObject(i) ?: continue
                    events.add(CompletedEvent(
                        ev.optString("id", ""),
                        ev.optString("title", "Download Complete"),
                        ev.optString("text", "")
                    ))
                }
            }
            NotifyStatus(
                present = true,
                active = obj.optInt("active", 0),
                title = obj.optString("title", "ADM Downloads"),
                text = obj.optString("text", ""),
                bgEnabled = obj.optBoolean("backgroundDownloadsEnabled", true),
                liveNotifs = obj.optBoolean("liveProgressNotifications", true),
                doneNotifs = obj.optBoolean("completionNotifications", true),
                completedEvents = events
            )
        } catch (_: Exception) {
            null
        }
    }

    private fun scheduleTick() {
        if (!tickPending.compareAndSet(false, true)) return
        try {
            ioExecutor.execute {
                var status: NotifyStatus? = null
                try {
                    refreshWifiStateNow()
                    status = readNotifyStatus()
                } catch (_: Exception) {
                }
                handler.post {
                    tickPending.set(false)
                    if (!isStopped) applyNotifyStatus(status)
                }
            }
        } catch (_: Exception) {
            tickPending.set(false)
        }
    }

    private fun applyNotifyStatus(status: NotifyStatus?) {
        if (isStopped || status == null) return
        try {
            if (!status.present) {
                idleTicks += 1
                if (idleTicks >= 5) {
                    stopFg()
                    isStopped = true
                    handler.removeCallbacks(ticker)
                    handler.removeCallbacksAndMessages(null)
                    stopSelf()
                }
                return
            }
            val active = status.active
            val title = status.title
            val text = status.text
            val bgEnabled = status.bgEnabled
            val liveNotifs = status.liveNotifs
            val doneNotifs = status.doneNotifs
            val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

            if (doneNotifs) {
                for (ev in status.completedEvents) {
                    val evId = ev.id
                    val added = if (evId.isEmpty() || !notifiedCompleted.add(evId)) {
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
                    if (!added) continue
                    val doneNotif = buildNotification(
                        completedChannelId,
                        ev.title,
                        ev.text,
                        false,
                        android.R.drawable.stat_sys_download_done
                    )
                    nm.notify(2000 + (evId.hashCode() and 0x0FFF), doneNotif)
                }
            }

            if (active > 0 && bgEnabled) {
                idleTicks = 0
                acquireWakeLock()
                val notifTitle = if (liveNotifs) title else "ADM Background Engine"
                val notifText = if (liveNotifs) text else "Running in background"
                val key = "$channelId|$notifTitle|$notifText|true"
                if (!isForeground) {
                    val notif = buildNotification(channelId, notifTitle, notifText, true, android.R.drawable.stat_sys_download)
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                        startForeground(notifId, notif, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
                    } else {
                        startForeground(notifId, notif)
                    }
                    isForeground = true
                    lastActiveNotifKey = key
                } else if (key != lastActiveNotifKey) {
                    val notif = buildNotification(channelId, notifTitle, notifText, true, android.R.drawable.stat_sys_download)
                    nm.notify(notifId, notif)
                    lastActiveNotifKey = key
                }
            } else if (active > 0 && liveNotifs) {
                idleTicks = 0
                releaseWakeLock()
                if (isForeground) {
                    stopFg()
                    lastActiveNotifKey = null
                }
                val key = "$channelId|$title|$text|true"
                if (key != lastActiveNotifKey) {
                    val notif = buildNotification(channelId, title, text, true, android.R.drawable.stat_sys_download)
                    nm.notify(notifId, notif)
                    lastActiveNotifKey = key
                }
            } else {
                releaseWakeLock()
                idleTicks += 1
                if (idleTicks >= 3 || !bgEnabled) {
                    stopFg()
                    if (!liveNotifs || active == 0) {
                        nm.cancel(notifId)
                        lastActiveNotifKey = null
                    }
                    if (!exporting.get()) {
                        isStopped = true
                        handler.removeCallbacks(ticker)
                        handler.removeCallbacksAndMessages(null)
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
        if (!exporting.compareAndSet(false, true)) return
        try {
            mediaExecutor.execute {
                try {
                    processMediaStoreQueueBlocking()
                } catch (e: Exception) {
                    Log.w("ADMStorage", "[storage] queue error: ${e.message}")
                } finally {
                    exporting.set(false)
                }
            }
        } catch (_: Exception) {
            exporting.set(false)
        }
    }

    private fun isPrivateAppPath(path: String, roots: List<File>): Boolean {
        return try {
            val target = File(path).canonicalFile
            for (root in roots) {
                val base = try { root.canonicalFile } catch (_: Exception) { continue }
                val prefix = base.absolutePath.trimEnd(File.separatorChar) + File.separator
                if (target.absolutePath.startsWith(prefix)) return true
            }
            false
        } catch (_: Exception) {
            false
        }
    }

    private fun privateRoots(): List<File> = listOfNotNull(
        try { canonicalDataDir() } catch (_: Exception) { null },
        try { filesDir } catch (_: Exception) { null },
        try { cacheDir } catch (_: Exception) { null },
        try { getExternalFilesDir(null) } catch (_: Exception) { null }
    )

    // Rust writes an ack line (dlId|privatePath) only after it has persisted the
    // exported public destination. Only then is the private source deleted.
    private fun processMediaStoreAcks(dataDir: File) {
        val ackFile = File(dataDir, "adm_mediastore_ack.txt")
        val ackProc = File(dataDir, "adm_mediastore_ack.processing")
        if (!ackProc.exists() && ackFile.exists()) {
            try {
                if (!ackFile.renameTo(ackProc)) return
            } catch (_: Exception) {
                return
            }
        }
        if (!ackProc.exists()) return
        val lines = try {
            ackProc.readLines().map { it.trim() }.filter { it.isNotEmpty() }
        } catch (_: Exception) {
            emptyList()
        } finally {
            try { ackProc.delete() } catch (_: Exception) {}
        }
        if (lines.isEmpty()) return
        val roots = privateRoots()
        for (line in lines) {
            val sep = line.indexOf('|')
            val path = if (sep > 0) line.substring(sep + 1).trim() else line
            if (path.isEmpty()) continue
            if (!isPrivateAppPath(path, roots)) {
                Log.w("ADMStorage", "[storage] skip non-private ack path")
                continue
            }
            try {
                val src = File(path)
                if (src.exists() && src.isFile && src.delete()) {
                    Log.i("ADMStorage", "[storage] deleted private source after ack ${src.name}")
                }
            } catch (_: Exception) {
            }
        }
    }

    private fun processMediaStoreQueueBlocking() {
        val dataDir = canonicalDataDir()
        try { dataDir.mkdirs() } catch (_: Exception) {}
        processMediaStoreAcks(dataDir)
        val qFile = File(dataDir, "adm_mediastore_queue.txt")
        val procFile = File(dataDir, "adm_mediastore_queue.processing")
        val legacyDir = legacyFile("adm_mediastore_queue.txt")?.parentFile
        if (legacyDir != null && legacyDir.absolutePath != dataDir.absolutePath) {
            try {
                val lq = File(legacyDir, "adm_mediastore_queue.txt")
                val lp = File(legacyDir, "adm_mediastore_queue.processing")
                if (lq.exists() && !qFile.exists() && !procFile.exists()) {
                    lq.renameTo(qFile)
                }
                if (lp.exists() && !procFile.exists()) {
                    lp.renameTo(procFile)
                }
            } catch (_: Exception) {
            }
        }
        if (!procFile.exists()) {
            if (!qFile.exists() || !qFile.renameTo(procFile)) return
        }
        val lines = try {
            procFile.readLines().map { it.trim() }.filter { it.isNotEmpty() }.distinct()
        } catch (_: Exception) {
            emptyList()
        } finally {
            try { procFile.delete() } catch (_: Exception) {}
        }
        if (lines.isEmpty()) return
        val exportedOut = File(dataDir, "adm_mediastore_exported.txt")
        val doneLedger = File(dataDir, "adm_mediastore_done.txt")
        val doneIds = HashSet<String>()
        try {
            if (doneLedger.exists()) {
                doneLedger.readLines().forEach { val t = it.trim(); if (t.isNotEmpty()) doneIds.add(t) }
            }
        } catch (_: Exception) {}
        try {
            if (exportedOut.exists()) {
                exportedOut.readLines().forEach { line ->
                    val sep = line.indexOf('|')
                    if (sep > 0) doneIds.add(line.substring(0, sep).trim())
                }
            }
        } catch (_: Exception) {}
        @Suppress("DEPRECATION")
        val publicDlDir = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)
        val publicDlPath = publicDlDir?.absolutePath
                for (entry in lines) {
                    val sep = entry.indexOf('|')
                    val dlId = if (sep > 0) entry.substring(0, sep).trim() else ""
                    val path = if (sep > 0) entry.substring(sep + 1).trim() else entry
                    if (dlId.isNotEmpty() && doneIds.contains(dlId)) {
                        Log.i("ADMStorage", "[storage] ledger hit, skipping duplicate export for $dlId")
                        continue
                    }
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
                        if (dlId.isNotEmpty()) {
                            try { doneLedger.appendText("$dlId\n") } catch (_: Exception) {}
                            doneIds.add(dlId)
                        }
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
                                    // Keep the private source until Rust acknowledges it has
                                    // persisted the public destination in SQLite.
                                    if (dlId.isNotEmpty()) {
                                        try {
                                            exportedOut.appendText("$dlId|$publicDest\n")
                                            doneLedger.appendText("$dlId\n")
                                            doneIds.add(dlId)
                                        } catch (_: Exception) {
                                        }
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
                        if (dlId.isNotEmpty()) {
                            try { doneLedger.appendText("$dlId\n") } catch (_: Exception) {}
                            doneIds.add(dlId)
                        }
                        Log.i("ADMStorage", "[storage] legacy scan ${src.name} ($expectedLen B)")
                    }
                }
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

import android.app.AlertDialog
import android.app.Dialog
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.res.ColorStateList
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorFilter
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.graphics.drawable.StateListDrawable
import android.net.Uri
import android.net.http.SslError
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.Message
import android.text.InputType
import android.text.TextUtils
import android.util.Log
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.Window
import android.view.WindowManager
import android.view.animation.AccelerateInterpolator
import android.view.animation.DecelerateInterpolator
import android.view.inputmethod.EditorInfo
import android.webkit.ConsoleMessage
import android.webkit.CookieManager
import android.webkit.GeolocationPermissions
import android.webkit.JavascriptInterface
import android.webkit.JsPromptResult
import android.webkit.JsResult
import android.webkit.MimeTypeMap
import android.webkit.PermissionRequest
import android.webkit.SslErrorHandler
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.CheckBox
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.widget.Toast
import com.google.android.gms.common.GoogleApiAvailability
import android.content.pm.PackageManager
import androidx.activity.result.ActivityResultContracts
import androidx.activity.result.contract.ActivityResultContracts.StartActivityForResult
import androidx.activity.result.ActivityResultLauncher
import androidx.fragment.app.FragmentActivity
import android.content.Intent
import android.util.Log
import androidx.activity.enableEdgeToEdge
import androidx.documentfile.provider.DocumentFile
import androidx.core.content.FileProvider
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import org.json.JSONArray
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
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import java.util.zip.GZIPInputStream
import java.util.zip.InflaterInputStream

class MainActivity : TauriActivity() {
  private val tag = "ADMCapture"
  companion object {
    private const val TOOLBAR_ROW_DP = 50
    private const val TOOLBAR_HEIGHT_DP = 52
    private const val PREFS = "adm_native_browser"
    private const val DESKTOP_UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"
    private val CAPTURE_KEYS = listOf("video", "audio", "documents", "subtitles", "torrents")
    // Video/CDN hosts are never blocked by the filter-list cache so playback and the
    // capture pipeline cannot be broken by an over-broad third-party list entry.
    private val VIDEO_HOSTS = setOf(
      "googlevideo.com", "youtube.com", "ytimg.com", "vimeo.com", "dailymotion.com",
      "netflix.com", "twitch.tv", "facebook.com", "instagram.com", "tiktok.com",
      "akamaihd.net", "cloudfront.net", "azureedge.net", "fastly.net", "jwpltx.com",
      "vimeocdn.com", "brightcove.com", "brightcove.net"
    )
    // Schemes normal browsing may hand to Wry / external apps. Anything else
    // (intent:, market:, custom app schemes) is treated as an ad-script redirect when
    // shields are active for the current site.
    private val ALLOWED_URL_SCHEMES = setOf(
      "http", "https", "about", "data", "blob", "javascript", "file", "content", "tauri",
      "mailto", "tel", "sms"
    )
  }
  private data class NativeTab(var url: String, var title: String)
  private var toolbarView: LinearLayout? = null
  private var urlInput: EditText? = null
  private var shieldIcon: ImageView? = null
  private var shieldDrawable: ShieldDrawable? = null
  private var shieldBadge: TextView? = null
  private var reloadButton: TextView? = null
  private var capturedButton: TextView? = null
  private var progressStrip: View? = null
  private var drawerBottomBar: LinearLayout? = null
  private var lastFullUrl: String = ""
  private var drawerTabsExpanded: Boolean = false
  private var drawerBookmarksExpanded: Boolean = false
  private var drawerHistoryExpanded: Boolean = false
  private var drawerScrim: FrameLayout? = null
  private var drawerPanel: LinearLayout? = null
  private var drawerContent: LinearLayout? = null
  private var drawerSubtitle: TextView? = null
  private var chromeVisible: Boolean = false
  private var drawerOpen: Boolean = false
  private var isLoading: Boolean = false
  private var currentUrl: String = ""
  private var currentTitle: String = ""
  private var lastLocalUiUrl: String = "http://tauri.localhost/"
  private val blockedCount = AtomicLong(0L)
  private var capturedCount: Int = 0
  private var desktopSite: Boolean = false
  private var bookmarksCache: MutableList<Pair<String, String>> = mutableListOf()
  private var historyCache: MutableList<Pair<String, String>> = mutableListOf()
  private val capturePrefs = HashMap<String, Boolean>()
  private val nativeTabs = mutableListOf<NativeTab>()
  private var activeTabIndex: Int = -1
  private var pendingViewAction: String? = null
  private var pendingCapturedItemJson: String? = null
  private var pendingDispatchActive: Boolean = false
  private var pendingCapturedListJson: String? = null
  private var pendingFolderPickedPath: String? = null
  private var pendingQrScanResult: String? = null
  private var pendingDlResultReqId: String? = null
  private var pendingDlResultOk: Boolean = false
  private var drawerWidthPx: Int = 0
  private var systemInsetTop: Int = 0
  private var systemInsetBottom: Int = 0
  private var systemInsetLeft: Int = 0
  private var systemInsetRight: Int = 0
  private var lastCapturedJson: String = "[]"
  private var lastState: JSONObject? = null
  private var lastRecordedHistoryUrl: String = ""
  private val captureExecutor = Executors.newSingleThreadExecutor()
  private val bridgeExecutor = Executors.newSingleThreadExecutor()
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
  // Full filter-list domain cache loaded from adblock_domains_cache.txt (written by
  // the Rust updater). Swapped atomically on update; matched by suffix walking.
  @Volatile private var blocklistDomains: Set<String> = emptySet()
  @Volatile private var blocklistVersion: Long = 0L
  @Volatile private var blocklistLoadedVersion: Long = -1L
  @Volatile private var blocklistCount: Int = 0
  @Volatile private var blocklistUpdatedAt: Long = 0L
  @Volatile private var blocklistUpdating: Boolean = false
  @Volatile private var currentPageHost: String = ""
  @Volatile private var lastBridgeLoadMs: Long = 0L
  @Volatile private var manifestCapturedOnPage: Boolean = false
  @Volatile private var currentPageIsLocalUi: Boolean = false
  @Volatile private var currentPageUrl: String = ""
  private var attachAttempts: Int = 0
  private var pickedFolder: String = ""

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    enableEdgeToEdge()
    loadNativeTabs()
    loadCapturePrefs()
    // Warm the bridge info + filter-list cache on a background thread so the first
    // external page already has the full blocklist loaded.
    bridgeExecutor.execute { loadBridgeInfo(true) }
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
          val bars = insets.getInsets(
            WindowInsetsCompat.Type.systemBars() or
              WindowInsetsCompat.Type.displayCutout() or
              WindowInsetsCompat.Type.ime()
          )
          systemInsetTop = bars.top
          systemInsetBottom = bars.bottom
          systemInsetLeft = bars.left
          systemInsetRight = bars.right
          view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
          applyDrawerInsets()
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

  override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
    super.onActivityResult(requestCode, resultCode, data)
    if (requestCode == 47832 && resultCode == android.app.Activity.RESULT_OK) {
      data?.data?.let { uri ->
        try {
          contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
          val path = uri.toString()
          mainHandler.post {
            pendingFolderPickedPath = path
            flushPendingLocalUiCallbacks()
          }
        } catch (e: Exception) {
          Log.w(tag, "[folder] onActivityResult failed: ${e.message}")
        }
      }
    } else if (requestCode == 47833 && resultCode == android.app.Activity.RESULT_OK) {
      // QR Scanner result
      val scannedResult = data?.getStringExtra("SCAN_RESULT") ?: data?.getStringExtra("qr_code") ?: ""
      if (scannedResult.isNotEmpty()) {
        mainHandler.post {
          pendingQrScanResult = scannedResult
          flushPendingLocalUiCallbacks()
        }
      } else {
        Log.w(tag, "[qr] onActivityResult returned empty result")
      }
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
    try {
      bridgeExecutor.shutdownNow()
    } catch (_: Exception) {
    }
    super.onDestroy()
  }

  @Deprecated("Deprecated in Java")
  override fun onBackPressed() {
    if (drawerOpen) {
      closeDrawer()
      return
    }
    super.onBackPressed()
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

  // Candidate directories where the Rust side may have written data files
  // (app_data_dir() maps to one of these on Android). Order matches loadBridgeInfo.
  private fun dataFileCandidates(name: String): List<File> {
    return listOfNotNull(
      filesDir?.let { File(it, name) },
      filesDir?.let { File(File(it, packageName), name) },
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) dataDir?.let { File(it, name) } else null,
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) dataDir?.let { File(File(it, "files"), name) } else null,
      getExternalFilesDir(null)?.let { File(it, name) }
    )
  }

  private fun findDataFile(name: String): File? = dataFileCandidates(name).firstOrNull { it.exists() }

  // Loads the cached filter-list domains into a HashSet when the bridge reports a
  // newer `adblockVersion` than the one currently loaded. The HashSet is swapped
  // atomically (@Volatile) so request interception never blocks on file IO.
  @Synchronized
  private fun loadAdblockCacheIfNeeded() {
    val target = blocklistVersion
    if (blocklistLoadedVersion == target && blocklistLoadedVersion >= 0L) return
    val f = findDataFile("adblock_domains_cache.txt")
    val set = HashSet<String>(32768)
    if (f != null) {
      try {
        f.bufferedReader().use { reader ->
          while (true) {
            val line = reader.readLine() ?: break
            val d = line.trim().lowercase()
            if (d.isNotEmpty() && !d.startsWith("#")) set.add(d)
          }
        }
      } catch (t: Throwable) {
        Log.w(tag, "[shield] blocklist cache read error: ${t.javaClass.simpleName}: ${t.message}")
      }
    }
    blocklistDomains = set
    if (set.isNotEmpty()) blocklistCount = set.size
    blocklistLoadedVersion = target
    Log.i(tag, "[shield] blocklist loaded count=${set.size} version=$target file=${f?.absolutePath ?: "missing"}")
  }

  @Synchronized
  private fun loadBridgeInfo(force: Boolean = false): Pair<Int, String>? {
    val now = System.currentTimeMillis()
    if (!force && bridgePort > 0 && bridgeToken.isNotEmpty() && (now - lastBridgeLoadMs) < 1500L) {
      return Pair(bridgePort, bridgeToken)
    }
    val candidates = dataFileCandidates("adm_capture_bridge.json")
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
            // Full filter-list cache: reload the HashSet only when the generation changes.
            blocklistVersion = obj.optLong("adblockVersion", 0L)
            blocklistUpdatedAt = obj.optLong("adblockUpdatedAt", blocklistUpdatedAt)
            val abCount = obj.optInt("adblockCount", 0)
            if (abCount > 0) blocklistCount = abCount
            if (blocklistLoadedVersion != blocklistVersion) {
              loadAdblockCacheIfNeeded()
            }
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

  // O(1) per label: walks parent suffixes (sub.ad.example.com -> ad.example.com -> example.com).
  private fun hostMatchesSet(host: String, set: Set<String>): Boolean {
    if (host.isEmpty() || set.isEmpty()) return false
    val clean = host.trim().trimEnd('.').lowercase()
    if (clean.isEmpty()) return false
    if (set.contains(clean)) return true
    var idx = clean.indexOf('.')
    while (idx >= 0 && idx + 1 < clean.length) {
      if (set.contains(clean.substring(idx + 1))) return true
      idx = clean.indexOf('.', idx + 1)
    }
    return false
  }

  // True when shields are enabled and the current top-level site is not allowlisted.
  private fun isShieldsActiveForCurrentSite(): Boolean {
    if (!shieldsEnabled) return false
    return !hostMatchesSet(currentPageHost, allowlist)
  }

  // Host-based ad/tracker match against user custom domains, DEFAULT_AD_HOSTS and the
  // full cached filter-list HashSet. Video/CDN hosts are exempt from the filter-list
  // cache so playback and media capture are never misblocked.
  private fun isBlockedAdHost(url: String): Boolean {
    return try {
      val host = URL(url).host.lowercase()
      if (host.isEmpty() || host == "127.0.0.1" || host == "localhost" || host == "tauri.localhost") return false
      if (hostMatchesSet(host, customDomains) || hostMatchesSet(host, adHosts)) return true
      if (hostMatchesSet(host, VIDEO_HOSTS)) return false
      hostMatchesSet(host, blocklistDomains)
    } catch (_: Exception) {
      false
    }
  }

  private fun isAdUrl(url: String): Boolean {
    if (!isShieldsActiveForCurrentSite()) return false
    return isBlockedAdHost(url)
  }

  // Popunder / ad-redirect URL patterns. When shields are active for the current
  // site these are silently swallowed (stay on the page, bump shield counter).
  private fun isPopunderUrl(lowUrl: String): Boolean {
    val low = lowUrl.lowercase()
    return low.contains("/afu.php") || low.contains("zoneid=") || low.contains("propellerads")
  }

  // URLs that must never be persisted into browser History: non-http(s) schemes
  // (intent://, market://, android-app://, ...) and ad-redirect/popunder URLs or
  // adblock-matched domains.
  private fun isBlockedOrAdHistoryUrl(url: String): Boolean {
    val low = url.trim().lowercase()
    if (!low.startsWith("http://") && !low.startsWith("https://")) return true
    if (isPopunderUrl(low)) return true
    return isBlockedAdHost(url.trim())
  }

  private fun reportShieldBlocked() {
    blockedCount.incrementAndGet()
    mainHandler.post { updateShieldUi() }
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

  private val mediaExtRegex = Regex("\\.(m3u8|mpd|ism/manifest|f4m|mp4|m4v|webm|mkv|mov|avi|flv|3gp|m2ts|ts|ogv|mp3|m4a|aac|flac|wav|ogg|opus|vtt|srt|ass|ssa|pdf|doc|docx|ppt|pptx|xls|xlsx|epub|zip|rar|7z|tar\\.gz|tgz|iso|exe|msi|apk|torrent)(\\?|$)")
  private val ignoreAssetRegex = Regex("\\.(css|woff2?|ttf|eot|otf|svg|ico|gif|jpe?g|png|webp|avif|bmp|wasm)(\\?|$)")
  private val tsSegmentRegex = Regex("\\.(ts|m4s|m4f|cmfv|cmfa)(\\?|$)")
  private val ignoreProbeRegex = Regex("\\.(css|woff2?|ttf|eot|otf|svg|ico|gif|jpe?g|png|webp|avif|bmp|wasm|ts|m4s|m4f|cmfv|cmfa)(\\?|$)")
  private val imageAssetRegex = Regex("\\.(jpe?g|png|webp|gif|svg|ico|avif|bmp)(\\?|$)")
  // Static assets/images and disguised numbered segments must never consume
  // sniff probes, even when the URL path contains streaming hints like "hls".
  private val staticProbeSkipRegex = Regex("\\.(js|mjs|css|map|woff2?|ttf|json|jpe?g|png|webp|gif|svg|ico)(\\?|$)")
  private val disguisedNumberedSegmentRegex = Regex("_[0-9]{2,}\\.[a-z0-9]{1,5}(\\?|$)|_[0-9]{3,}(\\?|$)")
  private val segmentPathRegex = Regex("(/(seg|segs|segment|segments|chunk|chunks|frag|frags|fragment|fragments)([-_/.]|$)|[/_.-](seg|segment|chunk|frag)[-_]?\\d+|/init\\.(mp4|m4s|webm)|/(stsd|init|header)\\.(mp4|m4s))")
  private val previewAdRegex = Regex("(preview|thumb|thumbnail|teaser|ad_clip|vast|vmap)")
  private val disguisedExtRegex = Regex("\\.(txt|bin|js|json|png|jpe?g|html?|php|aspx?)(\\?|$)")
  private val hlsResRegex = Regex("RESOLUTION=\\d+x(\\d+)", RegexOption.IGNORE_CASE)
  // Magic byte signatures for extensionless CDN URLs
  private val MP4_FTYP_SIGNATURES = setOf("ftyp", "mp41", "mp42", "isom", "iso2", "avc1", "mmp4")
  private val WEBM_EBML_HEADER = byteArrayOf(0x1A.toByte(), 0x45.toByte(), 0xDF.toByte(), 0xA3.toByte()) // EBML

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

  // Check if first bytes of a response match MP4 (ftyp at offset 4) or WebM (EBML header)
  private fun isMediaMagicBytes(bytes: ByteArray): Boolean {
    if (bytes.size < 12) return false
    // Check MP4 ftyp box at offset 4..8
    val ftyp = String(bytes.copyOfRange(4, minOf(8, bytes.size)), Charsets.US_ASCII).lowercase()
    if (MP4_FTYP_SIGNATURES.any { ftyp.startsWith(it) }) return true
    // Check WebM EBML header at offset 0
    if (bytes.size >= 4 && bytes[0] == 0x1A.toByte() && bytes[1] == 0x45.toByte() && bytes[2] == 0xDF.toByte() && bytes[3] == 0xA3.toByte()) return true
    return false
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
    val lowPath = low.substringBefore('?').substringBefore('#')
    if (staticProbeSkipRegex.containsMatchIn(lowPath)) return false
    if (disguisedNumberedSegmentRegex.containsMatchIn(lowPath)) return false
    if (segmentPathRegex.containsMatchIn(low)) return false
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
      low.contains("/hls/") ||
      low.contains("/m3/") ||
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
    quality: String? = null,
    title: String? = null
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
      if (!title.isNullOrEmpty()) sb.append("&title=").append(URLEncoder.encode(title, "UTF-8"))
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
    val json = fetchCapturedListJson()
    mainHandler.post {
      lastCapturedJson = json
      try {
        updateCapturedBadge(countEnabledCaptures(JSONArray(json)))
      } catch (_: Exception) {
      }
      pendingCapturedListJson = json
      flushPendingLocalUiCallbacks()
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

  // ---------------------------------------------------------------------------
  // Native browser shell: docked top toolbar + right-side slide-out drawer
  // ---------------------------------------------------------------------------

  private fun dp(v: Int): Int = (v * resources.displayMetrics.density + 0.5f).toInt()

  private fun toast(msg: String) {
    try {
      Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
    } catch (_: Exception) {
    }
  }

  private fun roundedBg(color: Int, radiusPx: Float, strokeColor: Int? = null): GradientDrawable {
    return GradientDrawable().apply {
      shape = GradientDrawable.RECTANGLE
      setColor(color)
      cornerRadius = radiusPx
      if (strokeColor != null) setStroke(dp(1), strokeColor)
    }
  }

  private fun pressableBg(normal: Int, pressed: Int, radiusDp: Int = 12, strokeColor: Int? = null): Drawable {
    val content = roundedBg(normal, dp(radiusDp).toFloat(), strokeColor)
    val mask = roundedBg(Color.WHITE, dp(radiusDp).toFloat())
    return RippleDrawable(ColorStateList.valueOf(Color.argb(60, 16, 185, 129)), content, mask)
  }

  private class ShieldDrawable : Drawable() {
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val stroke = Paint(Paint.ANTI_ALIAS_FLAG)
    private val path = Path()
    var enabledShields: Boolean = true
      set(value) {
        field = value
        invalidateSelf()
      }

    override fun draw(canvas: Canvas) {
      val b = bounds
      val w = b.width().toFloat()
      val h = b.height().toFloat()
      if (w <= 0f || h <= 0f) return
      val left = b.left.toFloat()
      val top = b.top.toFloat()
      path.reset()
      path.moveTo(left + w * 0.50f, top + h * 0.05f)
      path.lineTo(left + w * 0.88f, top + h * 0.19f)
      path.lineTo(left + w * 0.88f, top + h * 0.50f)
      path.cubicTo(left + w * 0.88f, top + h * 0.74f, left + w * 0.70f, top + h * 0.89f, left + w * 0.50f, top + h * 0.96f)
      path.cubicTo(left + w * 0.30f, top + h * 0.89f, left + w * 0.12f, top + h * 0.74f, left + w * 0.12f, top + h * 0.50f)
      path.lineTo(left + w * 0.12f, top + h * 0.19f)
      path.close()
      fill.style = Paint.Style.FILL
      fill.color = if (enabledShields) Color.rgb(16, 185, 129) else Color.rgb(115, 115, 115)
      canvas.drawPath(path, fill)
      stroke.style = Paint.Style.STROKE
      stroke.strokeWidth = w * 0.115f
      stroke.strokeCap = Paint.Cap.ROUND
      stroke.strokeJoin = Paint.Join.ROUND
      stroke.color = Color.rgb(10, 20, 16)
      path.reset()
      if (enabledShields) {
        path.moveTo(left + w * 0.31f, top + h * 0.50f)
        path.lineTo(left + w * 0.45f, top + h * 0.64f)
        path.lineTo(left + w * 0.70f, top + h * 0.37f)
      } else {
        path.moveTo(left + w * 0.34f, top + h * 0.34f)
        path.lineTo(left + w * 0.66f, top + h * 0.66f)
      }
      canvas.drawPath(path, stroke)
    }

    override fun setAlpha(alpha: Int) {
      fill.alpha = alpha
      stroke.alpha = alpha
      invalidateSelf()
    }

    override fun setColorFilter(colorFilter: ColorFilter?) {
      fill.colorFilter = colorFilter
      stroke.colorFilter = colorFilter
      invalidateSelf()
    }

    @Deprecated("Deprecated in Java")
    override fun getOpacity(): Int = PixelFormat.TRANSLUCENT
  }

  private fun buildToolbar() {
    if (toolbarView != null) return
    val root = LinearLayout(this).apply {
      orientation = LinearLayout.VERTICAL
      setBackgroundColor(Color.rgb(11, 15, 16))
      elevation = dp(6).toFloat()
      visibility = View.GONE
    }
    val row = LinearLayout(this).apply {
      orientation = LinearLayout.HORIZONTAL
      gravity = Gravity.CENTER_VERTICAL
      setPadding(dp(4), 0, dp(4), 0)
    }
    root.addView(row, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(TOOLBAR_ROW_DP - 1)))

    val back = TextView(this).apply {
      text = "←"
      contentDescription = "Back to ADM"
      gravity = Gravity.CENTER
      setTextColor(Color.rgb(229, 234, 232))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 21f)
      background = pressableBg(Color.TRANSPARENT, Color.rgb(30, 41, 43), 20)
      setOnClickListener { goBackToAdm() }
    }
    row.addView(back, LinearLayout.LayoutParams(dp(40), dp(40)).apply { marginEnd = dp(2) })

    val input = EditText(this).apply {
      hint = "Search or enter URL"
      setHintTextColor(Color.rgb(107, 122, 120))
      setTextColor(Color.rgb(229, 234, 232))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
      setSingleLine(true)
      inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
      imeOptions = EditorInfo.IME_ACTION_GO
      setSelectAllOnFocus(true)
      setPadding(dp(14), 0, dp(14), 0)
      background = roundedBg(Color.rgb(18, 24, 26), dp(19).toFloat(), Color.rgb(30, 41, 43))
      setOnFocusChangeListener { _, hasFocus ->
        if (hasFocus) {
          // Unfocused state shows a clean host only; on focus reveal the full URL and select it.
          val full = lastFullUrl
          if (full.isNotEmpty() && text.toString() != full) {
            setText(full)
          }
          post {
            try {
              if (text.isNotEmpty()) setSelection(0, text.length)
            } catch (_: Exception) {
            }
          }
        } else {
          val full = lastFullUrl
          if (full.isNotEmpty() && text.toString() == full) {
            val display = displayHostForUrl(full)
            if (display.isNotEmpty()) {
              setText(display)
              try {
                setSelection(0)
              } catch (_: Exception) {
              }
            }
          }
        }
      }
      setOnEditorActionListener { _, actionId, _ ->
        if (actionId == EditorInfo.IME_ACTION_GO || actionId == EditorInfo.IME_ACTION_SEARCH || actionId == EditorInfo.IME_ACTION_DONE || actionId == EditorInfo.IME_ACTION_SEND) {
          navigateFromOmnibox()
          true
        } else {
          false
        }
      }
    }
    row.addView(input, LinearLayout.LayoutParams(0, dp(38), 1f).apply { marginEnd = dp(4) })

    val shieldWrap = FrameLayout(this).apply {
      contentDescription = "Ad-blocker shields"
      background = pressableBg(Color.TRANSPARENT, Color.rgb(30, 41, 43), 20)
      setOnClickListener { setShieldsEnabled(!shieldsEnabled) }
      setOnLongClickListener { showShieldQuickInfo(); true }
    }
    val icon = ImageView(this)
    val drawable = ShieldDrawable()
    icon.setImageDrawable(drawable)
    icon.setPadding(dp(2), dp(2), dp(2), dp(2))
    shieldWrap.addView(icon, FrameLayout.LayoutParams(dp(24), dp(24), Gravity.CENTER))
    val badge = TextView(this).apply {
      gravity = Gravity.CENTER
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 8.5f)
      typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
      setTextColor(Color.WHITE)
      setPadding(dp(3), 0, dp(3), 0)
      minWidth = dp(15)
      minHeight = dp(15)
      background = roundedBg(Color.rgb(16, 185, 129), dp(8).toFloat())
      visibility = View.GONE
    }
    shieldWrap.addView(badge, FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, dp(16), Gravity.TOP or Gravity.END).apply {
      topMargin = dp(4)
      marginEnd = dp(1)
    })
    row.addView(shieldWrap, LinearLayout.LayoutParams(dp(40), dp(40)))

    val reload = TextView(this).apply {
      text = "↻"
      contentDescription = "Reload"
      gravity = Gravity.CENTER
      setTextColor(Color.rgb(229, 234, 232))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 20f)
      background = pressableBg(Color.TRANSPARENT, Color.rgb(30, 41, 43), 20)
      setOnClickListener { toggleReloadStop() }
    }
    row.addView(reload, LinearLayout.LayoutParams(dp(36), dp(40)))

    val captured = TextView(this).apply {
      text = "↓ 0"
      contentDescription = "Captured media"
      gravity = Gravity.CENTER
      setTextColor(Color.rgb(52, 211, 153))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
      typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
      setPadding(dp(10), 0, dp(10), 0)
      minWidth = dp(46)
      background = RippleDrawable(
        ColorStateList.valueOf(Color.argb(60, 16, 185, 129)),
        roundedBg(Color.rgb(15, 42, 34), dp(15).toFloat(), Color.rgb(16, 185, 129)),
        roundedBg(Color.WHITE, dp(15).toFloat())
      )
      setOnClickListener { openCapturedSheet() }
    }
    row.addView(captured, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, dp(34)).apply {
      marginStart = dp(2)
      marginEnd = dp(2)
    })

    val menu = TextView(this).apply {
      text = "⋮"
      contentDescription = "Browser menu"
      gravity = Gravity.CENTER
      setTextColor(Color.rgb(229, 234, 232))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 23f)
      typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
      background = pressableBg(Color.TRANSPARENT, Color.rgb(30, 41, 43), 20)
      setOnClickListener { openDrawer() }
    }
    row.addView(menu, LinearLayout.LayoutParams(dp(36), dp(40)))

    val hairline = View(this).apply { setBackgroundColor(Color.rgb(30, 41, 43)) }
    root.addView(hairline, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1)))

    val strip = View(this).apply {
      setBackgroundColor(Color.rgb(16, 185, 129))
      visibility = View.GONE
    }
    root.addView(strip, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(2)))

    toolbarView = root
    urlInput = input
    shieldIcon = icon
    shieldDrawable = drawable
    shieldBadge = badge
    reloadButton = reload
    capturedButton = captured
    progressStrip = strip
    updateShieldUi()
    updateCapturedBadge(capturedCount)
  }

  // Clean host/domain for the unfocused omnibox: "google.com", "cineby.fi" — never a
  // scheme fragment or a tail-truncated URL.
  private fun displayHostForUrl(url: String?): String {
    val t = (url ?: "").trim()
    if (t.isEmpty()) return ""
    return try {
      val u = URL(t)
      val host = u.host?.lowercase() ?: return cleanUrlForDisplay(t)
      val port = u.port
      val isDefault = port <= 0 ||
        (u.protocol.equals("https", ignoreCase = true) && port == 443) ||
        (u.protocol.equals("http", ignoreCase = true) && port == 80)
      val suffix = if (!isDefault) ":$port" else ""
      val clean = if (host.startsWith("www.")) host.substring(4) else host
      clean + suffix
    } catch (_: Exception) {
      cleanUrlForDisplay(t)
    }
  }

  private fun updateUrlField(url: String?) {
    val input = urlInput ?: return
    if (url.isNullOrEmpty()) return
    lastFullUrl = url
    if (input.hasFocus()) return
    val display = displayHostForUrl(url)
    if (display.isEmpty() || input.text.toString() == display) return
    input.setText(display)
    try {
      input.setSelection(0)
    } catch (_: Exception) {
    }
  }

  private fun updateShieldUi() {
    val enabled = shieldsEnabled
    shieldDrawable?.enabledShields = enabled
    shieldIcon?.invalidate()
    val badge = shieldBadge ?: return
    val count = blockedCount.get().coerceAtLeast(0L)
    if (!enabled) {
      badge.visibility = View.VISIBLE
      badge.text = "off"
      badge.setTextColor(Color.rgb(212, 212, 212))
      badge.background = roundedBg(Color.rgb(64, 64, 64), dp(8).toFloat())
      return
    }
    if (count > 0) {
      badge.visibility = View.VISIBLE
      badge.text = if (count > 999L) "999+" else count.toString()
      badge.setTextColor(Color.WHITE)
      badge.background = roundedBg(Color.rgb(16, 185, 129), dp(8).toFloat())
    } else {
      badge.visibility = View.GONE
    }
  }

  private fun updateCapturedBadge(count: Int) {
    capturedCount = count
    val btn = capturedButton ?: return
    btn.text = "↓ $count"
  }

  private fun isLocalUiUrl(url: String?): Boolean {
    val raw = url?.trim().orEmpty()
    if (raw.isEmpty()) return false
    val uri = try { Uri.parse(raw) } catch (_: Exception) { return false }
    val scheme = uri.scheme?.lowercase() ?: return false
    if (scheme != "http" && scheme != "https") return false
    val host = uri.host?.lowercase() ?: return false
    val port = uri.port
    val defaultPort = (scheme == "http" && port == 80) || (scheme == "https" && port == 443)
    return when (host) {
      "tauri.localhost" -> port == -1 || defaultPort
      "localhost", "127.0.0.1" -> port == -1 || port == 1420 || defaultPort
      else -> false
    }
  }

  private fun updatePageTrust(url: String?) {
    currentPageUrl = url.orEmpty()
    currentPageIsLocalUi = isLocalUiUrl(url)
  }

  private fun isTrustedBridgeCaller(): Boolean = isLocalUiUrl(currentPageUrl)

  private fun evalOnActiveLocalUi(js: String): Boolean {
    val wv = activeWebView ?: return false
    val url = try { wv.url } catch (_: Exception) { null }
    if (!isLocalUiUrl(url)) return false
    return try {
      wv.evaluateJavascript(js, null)
      true
    } catch (_: Throwable) {
      false
    }
  }

  private fun flushPendingLocalUiCallbacks() {
    val wv = activeWebView ?: return
    val url = try { wv.url } catch (_: Exception) { null }
    if (!isLocalUiUrl(url)) return
    val listJson = pendingCapturedListJson
    if (listJson != null) {
      val quoted = JSONObject.quote(listJson)
      try {
        wv.evaluateJavascript(
          "try{if(window.__admReceiveCapturedList){window.__admReceiveCapturedList(JSON.parse($quoted));}}catch(_){}",
          null
        )
        pendingCapturedListJson = null
      } catch (_: Throwable) {
      }
    }
    val folderPath = pendingFolderPickedPath
    if (folderPath != null) {
      val q = JSONObject.quote(folderPath)
      try {
        wv.evaluateJavascript("try{if(window.__admOnFolderPicked){window.__admOnFolderPicked($q);}}catch(_){}", null)
        pendingFolderPickedPath = null
      } catch (_: Throwable) {
      }
    }
    val reqId = pendingDlResultReqId
    if (reqId != null) {
      val qId = JSONObject.quote(reqId)
      val ok = pendingDlResultOk
      try {
        wv.evaluateJavascript("try{if(window.__admOnDlResult){window.__admOnDlResult($qId,$ok);}}catch(_){}", null)
        pendingDlResultReqId = null
      } catch (_: Throwable) {
      }
    }
    val qrResult = pendingQrScanResult
    if (qrResult != null) {
      try {
        val quoted = JSONObject.quote(qrResult)
        wv.evaluateJavascript("try{if(window.__admOnQrScanned){window.__admOnQrScanned(JSON.parse($quoted));}}catch(_){}", null)
        pendingQrScanResult = null
      } catch (_: Throwable) {
      }
    }
  }

  private fun applyChromeVisibility() {
    val show = !currentPageIsLocalUi
    chromeVisible = show
    val tb = toolbarView ?: return
    tb.visibility = if (show) View.VISIBLE else View.GONE
    val wv = activeWebView ?: findWebView(window.decorView) ?: return
    val lp = wv.layoutParams
    if (lp is ViewGroup.MarginLayoutParams) {
      val top = if (show) dp(TOOLBAR_HEIGHT_DP) else 0
      if (lp.topMargin != top) {
        lp.topMargin = top
        wv.layoutParams = lp
      }
    }
  }

  private fun attachNativeChrome(wv: WebView) {
    if (toolbarView == null) buildToolbar()
    val content = findViewById<ViewGroup>(android.R.id.content)
    val tb = toolbarView
    if (content != null && tb != null && tb.parent == null) {
      try {
        content.addView(tb, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(TOOLBAR_HEIGHT_DP), Gravity.TOP))
      } catch (t: Throwable) {
        Log.w(tag, "[browser] toolbar attach failed: ${t.message}")
      }
    }
    ensureDrawer()
    val current = try { wv.url } catch (_: Exception) { null }
    if (!current.isNullOrBlank()) {
      val local = isLocalUiUrl(current)
      updatePageTrust(current)
      if (!local) {
        currentUrl = current
        try {
          currentPageHost = URL(current).host.lowercase()
        } catch (_: Exception) {
        }
      } else if (current.startsWith("http://tauri.localhost") || current.startsWith("http://127.0.0.1") || current.startsWith("http://localhost")) {
        lastLocalUiUrl = current
      }
      updateUrlField(current)
    }
    applyChromeVisibility()
    updateShieldUi()
  }

  private fun ensureDrawer() {
    if (drawerScrim != null) return
    val decor = window.decorView as? ViewGroup ?: return
    val screenW = resources.displayMetrics.widthPixels
    val panelW = minOf(dp(348), (screenW * 0.9f).toInt().coerceAtLeast(dp(268)))
    val scrim = FrameLayout(this).apply {
      setBackgroundColor(Color.argb(190, 0, 0, 0))
      visibility = View.GONE
      alpha = 0f
      setOnClickListener { closeDrawer() }
    }
    val panel = LinearLayout(this).apply {
      orientation = LinearLayout.VERTICAL
      background = GradientDrawable().apply {
        shape = GradientDrawable.RECTANGLE
        setColor(Color.rgb(18, 24, 26))
        val r = dp(20).toFloat()
        cornerRadii = floatArrayOf(r, r, 0f, 0f, 0f, 0f, r, r)
      }
      elevation = dp(18).toFloat()
      visibility = View.GONE
      translationX = panelW.toFloat()
      isClickable = true
    }
    val scroll = ScrollView(this).apply {
      isFillViewport = true
      clipToPadding = false
      setBackgroundColor(Color.TRANSPARENT)
      isVerticalScrollBarEnabled = false
    }
    val content = LinearLayout(this).apply {
      orientation = LinearLayout.VERTICAL
      setPadding(dp(16), dp(14), dp(16), dp(14))
    }
    scroll.addView(content)
    panel.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))

    // Sticky bottom bar: Downloads | File Transfer | Browser | Settings
    val barWrap = LinearLayout(this).apply {
      orientation = LinearLayout.VERTICAL
      setBackgroundColor(Color.rgb(18, 24, 26))
    }
    barWrap.addView(View(this).apply { setBackgroundColor(Color.rgb(30, 41, 43)) }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1)))
    val bar = LinearLayout(this).apply {
      orientation = LinearLayout.HORIZONTAL
      gravity = Gravity.CENTER_VERTICAL
      setPadding(dp(16), dp(10), dp(16), dp(10))
    }
    val barDownloads = makeButton("Downloads", true) { jumpToAdmView("downloads") }
    val barFileTransfer = makeButton("File Transfer", true) { jumpToAdmView("media") }
    val barBrowser = makeButton("Browser", true) { jumpToAdmView("browser") }
    val barSettings = makeButton("Settings", false) { jumpToAdmView("settings") }
    bar.addView(barDownloads, LinearLayout.LayoutParams(0, dp(44), 1f).apply { marginEnd = dp(8) })
    bar.addView(barFileTransfer, LinearLayout.LayoutParams(0, dp(44), 1f).apply { marginEnd = dp(8) })
    bar.addView(barBrowser, LinearLayout.LayoutParams(0, dp(44), 1f).apply { marginEnd = dp(8) })
    bar.addView(barSettings, LinearLayout.LayoutParams(0, dp(44), 1f))
    barWrap.addView(bar, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    panel.addView(barWrap, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

    decor.addView(scrim, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
    decor.addView(panel, FrameLayout.LayoutParams(panelW, ViewGroup.LayoutParams.MATCH_PARENT, Gravity.END or Gravity.TOP))
    drawerScrim = scrim
    drawerPanel = panel
    drawerContent = content
    drawerBottomBar = bar
    drawerWidthPx = panelW
    applyDrawerInsets()
  }

  private fun applyDrawerInsets() {
    // systemInsetTop already folds in systemBars() + displayCutout() + ime() so the
    // header and History never sit behind the status bar clock or a camera cutout.
    drawerContent?.setPadding(dp(16), dp(14) + systemInsetTop, dp(16), dp(14))
    drawerBottomBar?.setPadding(dp(16), dp(10), dp(16), dp(10) + systemInsetBottom)
  }

  private fun openDrawer() {
    if (drawerOpen) return
    ensureDrawer()
    val panel = drawerPanel ?: return
    val scrim = drawerScrim ?: return
    drawerOpen = true
    populateDrawer(lastState)
    scrim.visibility = View.VISIBLE
    scrim.alpha = 0f
    panel.visibility = View.VISIBLE
    panel.translationX = drawerWidthPx.toFloat()
    scrim.animate().alpha(1f).setDuration(200L).start()
    panel.animate().translationX(0f).setDuration(230L).setInterpolator(DecelerateInterpolator()).start()
    refreshBrowserStateAsync(true)
    refreshCapturedBadgeAsync()
  }

  private fun closeDrawer() {
    if (!drawerOpen) return
    drawerOpen = false
    val panel = drawerPanel ?: return
    val scrim = drawerScrim ?: return
    scrim.animate().alpha(0f).setDuration(170L).withEndAction {
      if (!drawerOpen) scrim.visibility = View.GONE
    }.start()
    panel.animate().translationX(drawerWidthPx.toFloat()).setDuration(190L).setInterpolator(AccelerateInterpolator()).withEndAction {
      if (!drawerOpen) panel.visibility = View.GONE
    }.start()
  }

  private fun bridgeRequestJson(path: String, params: Map<String, String> = emptyMap(), timeoutMs: Int = 2500): JSONObject? {
    val info = loadBridgeInfo(true) ?: return null
    var conn: HttpURLConnection? = null
    return try {
      val sb = StringBuilder("http://127.0.0.1:")
        .append(info.first)
        .append(path)
        .append("?token=")
        .append(URLEncoder.encode(info.second, "UTF-8"))
      for ((k, v) in params) {
        sb.append("&").append(URLEncoder.encode(k, "UTF-8")).append("=").append(URLEncoder.encode(v, "UTF-8"))
      }
      conn = (URL(sb.toString()).openConnection() as HttpURLConnection).apply {
        connectTimeout = minOf(timeoutMs, 5000)
        readTimeout = timeoutMs
        requestMethod = "GET"
      }
      if (conn.responseCode in 200..299) {
        val body = conn.inputStream?.bufferedReader()?.use { it.readText() } ?: ""
        if (body.startsWith("{")) JSONObject(body) else null
      } else {
        null
      }
    } catch (t: Throwable) {
      Log.w(tag, "[browser] bridge request failed ($path): ${t.javaClass.simpleName}: ${t.message}")
      null
    } finally {
      try {
        conn?.disconnect()
      } catch (_: Exception) {
      }
    }
  }

  private fun refreshBrowserStateAsync(repopulateIfOpen: Boolean = true) {
    bridgeExecutor.execute {
      val obj = bridgeRequestJson("/browser/state")
      mainHandler.post {
        if (obj != null) {
          applyBrowserState(obj)
          if (repopulateIfOpen && drawerOpen) populateDrawer(obj)
        } else {
          updateShieldUi()
        }
      }
    }
  }

  private fun applyBrowserState(obj: JSONObject) {
    lastState = obj
    shieldsEnabled = obj.optBoolean("shields", shieldsEnabled)
    blockedCount.set(obj.optLong("blockedCount", blockedCount.get()).coerceAtLeast(0L))
    allowlist = jsonArrayToSet(obj, "allowlist")
    customDomains = jsonArrayToSet(obj, "customDomains")
    incognitoMode = obj.optBoolean("incognito", incognitoMode)
    bookmarksCache = pairsFromJson(obj.optJSONArray("bookmarks")).toMutableList()
    historyCache = pairsFromJson(obj.optJSONArray("history")).toMutableList()
    // Filter-list cache status reported by the Rust engine.
    val prevLoadedVersion = blocklistLoadedVersion
    blocklistVersion = obj.optLong("blocklistVersion", blocklistVersion)
    blocklistUpdatedAt = obj.optLong("blocklistUpdatedAt", blocklistUpdatedAt)
    val abCount = obj.optInt("blocklistCount", -1)
    if (abCount >= 0) blocklistCount = abCount
    if (blocklistVersion != prevLoadedVersion) {
      captureExecutor.execute { loadAdblockCacheIfNeeded() }
    }
    updateShieldUi()
  }

  private fun formatUpdatedAgo(epochSecs: Long): String {
    if (epochSecs <= 0L) return "never"
    val diff = (System.currentTimeMillis() / 1000L) - epochSecs
    return when {
      diff < 60L -> "just now"
      diff < 3600L -> "${diff / 60L} min ago"
      diff < 86400L -> "${diff / 3600L} h ago"
      diff < 7 * 86400L -> "${diff / 86400L} d ago"
      else -> java.text.SimpleDateFormat("MMM d, yyyy", java.util.Locale.US).format(java.util.Date(epochSecs * 1000L))
    }
  }

  // Manual "Update blocklists" action from the drawer. Runs the network refresh on
  // the bridge executor (never the main thread), then reloads the native HashSet.
  private fun updateAdblockBlocklists() {
    if (blocklistUpdating) return
    blocklistUpdating = true
    if (drawerOpen) populateDrawer(lastState)
    toast("Updating blocklists…")
    bridgeExecutor.execute {
      // Generous read timeout: the Rust engine may spend tens of seconds fetching lists.
      val res = bridgeRequestJson("/browser/adblock/update", emptyMap(), 90000)
      val stateObj = if (res != null) bridgeRequestJson("/browser/state") else null
      if (stateObj != null) {
        // Reload the domain cache on this worker thread before the UI shows the new count.
        blocklistVersion = stateObj.optLong("blocklistVersion", blocklistVersion)
        loadAdblockCacheIfNeeded()
      }
      mainHandler.post {
        blocklistUpdating = false
        if (stateObj != null) {
          applyBrowserState(stateObj)
          if (drawerOpen) populateDrawer(stateObj)
        } else if (drawerOpen) {
          populateDrawer(lastState)
        }
        val refreshed = res?.optBoolean("refreshed", false) == true
        val offline = res?.optBoolean("offline", false) == true
        val count = res?.optInt("count", blocklistCount) ?: blocklistCount
        val formatted = String.format(java.util.Locale.US, "%,d", count)
        val msg = when {
          res == null -> "Could not reach the ADM blocklist engine"
          refreshed -> "Blocklists updated: $formatted domains"
          offline -> "Offline — using $formatted cached domains"
          count > 0 -> "Using $formatted cached domains"
          else -> "Update failed — check your connection"
        }
        toast(msg)
        Log.i(tag, "[shield] blocklist update refreshed=$refreshed offline=$offline count=$count")
      }
    }
  }

  private fun pairsFromJson(arr: JSONArray?): List<Pair<String, String>> {
    val out = ArrayList<Pair<String, String>>()
    if (arr == null) return out
    for (i in 0 until arr.length()) {
      val pair = arr.optJSONArray(i) ?: continue
      val url = pair.optString(0, "")
      if (url.isEmpty()) continue
      val title = pair.optString(1, url)
      out.add(Pair(url, title))
    }
    return out
  }

  private fun refreshCapturedBadgeAsync() {
    bridgeExecutor.execute {
      val json = fetchCapturedListJson()
      mainHandler.post {
        lastCapturedJson = json
        val arr = try {
          JSONArray(json)
        } catch (_: Exception) {
          JSONArray()
        }
        updateCapturedBadge(countEnabledCaptures(arr))
      }
    }
  }

  private fun itemKindBucket(kind: String): String {
    return when (kind.lowercase()) {
      "directvideo", "hls", "dash" -> "video"
      "directaudio" -> "audio"
      "subtitle" -> "subtitles"
      "torrent" -> "torrents"
      else -> "documents"
    }
  }

  private fun countEnabledCaptures(arr: JSONArray): Int {
    var n = 0
    for (i in 0 until arr.length()) {
      val o = arr.optJSONObject(i) ?: continue
      if (capturePrefs[itemKindBucket(o.optString("kind", "unknown"))] ?: true) n += 1
    }
    return n
  }

  private fun hostOf(url: String): String {
    if (url.startsWith("magnet:", ignoreCase = true)) return "Torrent magnet"
    return try {
      val u = URL(url)
      val h = u.host ?: ""
      if (h.startsWith("www.")) h.substring(4) else h
    } catch (_: Exception) {
      url
    }
  }

  private fun cleanUrlForDisplay(url: String): String {
    val t = url.trim()
    val noScheme = when {
      t.startsWith("https://") -> t.substring(8)
      t.startsWith("http://") -> t.substring(7)
      else -> t
    }
    return if (noScheme.length > 72) noScheme.substring(0, 72) + "…" else noScheme
  }

  private fun formatBytesCompact(bytes: Long): String {
    if (bytes < 1024L) return "$bytes B"
    val units = arrayOf("KB", "MB", "GB", "TB")
    var value = bytes.toDouble() / 1024.0
    var idx = 0
    while (value >= 1024.0 && idx < units.size - 1) {
      value /= 1024.0
      idx += 1
    }
    return if (value >= 100.0) {
      String.format(java.util.Locale.US, "%.0f %s", value, units[idx])
    } else {
      String.format(java.util.Locale.US, "%.1f %s", value, units[idx])
    }
  }

  private fun addSectionHeader(content: LinearLayout, heading: String, topDp: Int = 14) {
    val tv = TextView(this).apply {
      text = heading.uppercase()
      setTextColor(Color.rgb(16, 185, 129))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 11f)
      typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
      letterSpacing = 0.08f
      setPadding(dp(4), dp(topDp), dp(4), dp(6))
    }
    content.addView(tv, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
  }

  private fun addDivider(content: LinearLayout) {
    val v = View(this).apply { setBackgroundColor(Color.rgb(30, 41, 43)) }
    content.addView(v, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1)).apply {
      topMargin = dp(8)
      bottomMargin = dp(2)
    })
  }

  private fun rowLp(): LinearLayout.LayoutParams {
    return LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
      bottomMargin = dp(4)
    }
  }

  private fun makeRow(title: String, subtitle: String?, trailing: String?, onClick: (() -> Unit)?): LinearLayout {
    val row = LinearLayout(this).apply {
      orientation = LinearLayout.HORIZONTAL
      gravity = Gravity.CENTER_VERTICAL
      setPadding(dp(10), dp(8), dp(10), dp(8))
      if (onClick != null) {
        background = pressableBg(Color.rgb(18, 24, 26), Color.rgb(30, 41, 43), 12)
        setOnClickListener { onClick() }
      } else {
        setBackgroundColor(Color.TRANSPARENT)
      }
    }
    val texts = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
    texts.addView(TextView(this).apply {
      text = title
      setTextColor(Color.rgb(229, 234, 232))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
      maxLines = 1
      ellipsize = TextUtils.TruncateAt.END
    }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    if (!subtitle.isNullOrEmpty()) {
      texts.addView(TextView(this).apply {
        text = subtitle
        setTextColor(Color.rgb(139, 154, 151))
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 11f)
        maxLines = 1
        ellipsize = TextUtils.TruncateAt.END
      }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }
    row.addView(texts, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
    if (!trailing.isNullOrEmpty()) {
      val tr = TextView(this).apply {
        text = trailing
        setTextColor(Color.rgb(52, 211, 153))
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
        typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
        setPadding(dp(8), 0, 0, 0)
      }
      row.addView(tr, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }
    return row
  }

  private fun makeButton(label: String, primary: Boolean, onClick: () -> Unit): TextView {
    return TextView(this).apply {
      text = label
      gravity = Gravity.CENTER
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
      typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
      setTextColor(if (primary) Color.rgb(4, 19, 14) else Color.rgb(229, 234, 232))
      setPadding(dp(12), dp(9), dp(12), dp(9))
      background = pressableBg(
        if (primary) Color.rgb(16, 185, 129) else Color.rgb(30, 41, 43),
        if (primary) Color.rgb(52, 211, 153) else Color.rgb(38, 52, 55),
        12
      )
      setOnClickListener { onClick() }
    }
  }

  private fun makeSwitchRowView(
    heading: String,
    subtitle: String?,
    checked: Boolean,
    onChange: (Boolean) -> Unit
  ): LinearLayout {
    val row = LinearLayout(this).apply {
      orientation = LinearLayout.HORIZONTAL
      gravity = Gravity.CENTER_VERTICAL
      setPadding(dp(10), dp(7), dp(6), dp(7))
      background = pressableBg(Color.rgb(18, 24, 26), Color.rgb(30, 41, 43), 12)
    }
    val texts = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
    texts.addView(TextView(this).apply {
      text = heading
      setTextColor(Color.rgb(229, 234, 232))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
    }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    if (!subtitle.isNullOrEmpty()) {
      texts.addView(TextView(this).apply {
        text = subtitle
        setTextColor(Color.rgb(139, 154, 151))
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 11f)
        maxLines = 2
      }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }
    row.addView(texts, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
    val sw = android.widget.Switch(this).apply {
      isChecked = checked
      thumbTintList = ColorStateList(
        arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
        intArrayOf(Color.rgb(16, 185, 129), Color.rgb(190, 200, 197))
      )
      trackTintList = ColorStateList(
        arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
        intArrayOf(Color.rgb(6, 95, 70), Color.rgb(40, 52, 55))
      )
      setOnCheckedChangeListener { _, isChecked -> onChange(isChecked) }
    }
    row.addView(sw, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
      marginStart = dp(6)
    })
    return row
  }

  private fun addSwitchRow(
    content: LinearLayout,
    heading: String,
    subtitle: String?,
    checked: Boolean,
    onChange: (Boolean) -> Unit
  ): android.widget.Switch {
    val row = makeSwitchRowView(heading, subtitle, checked, onChange)
    content.addView(row, rowLp())
    return row.getChildAt(1) as android.widget.Switch
  }

  private fun makeStatTile(label: String, value: String, valueColor: Int): LinearLayout {
    val tile = LinearLayout(this).apply {
      orientation = LinearLayout.VERTICAL
      setPadding(dp(10), dp(7), dp(10), dp(7))
      background = roundedBg(Color.rgb(18, 24, 26), dp(10).toFloat())
    }
    tile.addView(TextView(this).apply {
      text = label.uppercase()
      setTextColor(Color.rgb(139, 154, 151))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 9.5f)
      typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
      letterSpacing = 0.08f
    }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    tile.addView(TextView(this).apply {
      text = value
      setTextColor(valueColor)
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
      typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
    }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    return tile
  }

  private fun addCollapsibleHeader(content: LinearLayout, title: String, count: Int, expanded: Boolean, onToggle: () -> Unit) {
    val row = LinearLayout(this).apply {
      orientation = LinearLayout.HORIZONTAL
      gravity = Gravity.CENTER_VERTICAL
      setPadding(dp(4), dp(12), dp(4), dp(6))
      background = pressableBg(Color.TRANSPARENT, Color.rgb(30, 41, 43), 8)
      setOnClickListener { onToggle() }
    }
    row.addView(TextView(this).apply {
      text = "${title.uppercase()} ($count)"
      setTextColor(Color.rgb(16, 185, 129))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 11f)
      typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
      letterSpacing = 0.08f
    }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
    row.addView(TextView(this).apply {
      text = if (expanded) "▾" else "▸"
      setTextColor(Color.rgb(139, 154, 151))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
      setPadding(dp(8), 0, dp(2), 0)
    }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    content.addView(row, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
  }

  private fun makeShowAllButton(expanded: Boolean, total: Int, onToggle: () -> Unit): TextView {
    return makeButton(if (expanded) "Show less" else "Show all ($total)", false, onToggle).apply {
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f)
      setPadding(dp(12), dp(8), dp(12), dp(8))
    }
  }

  private fun populateDrawer(state: JSONObject?) {
    val content = drawerContent ?: return
    content.removeAllViews()
    val shieldsOn = state?.optBoolean("shields", shieldsEnabled) ?: shieldsEnabled
    val blockedVal = state?.optLong("blockedCount", blockedCount.get()) ?: blockedCount.get()
    val allowSet: Set<String> = if (state != null && state.has("allowlist")) jsonArrayToSet(state, "allowlist") else allowlist
    val incognitoVal = state?.optBoolean("incognito", incognitoMode) ?: incognitoMode
    val bookmarks = if (state != null && state.has("bookmarks")) pairsFromJson(state.optJSONArray("bookmarks")) else bookmarksCache.toList()
    val history = if (state != null && state.has("history")) pairsFromJson(state.optJSONArray("history")) else historyCache.toList()

    // --- Header: ADM Browser / current host / close
    val header = LinearLayout(this).apply {
      orientation = LinearLayout.HORIZONTAL
      gravity = Gravity.CENTER_VERTICAL
      setPadding(0, 0, 0, dp(10))
    }
    val headerTexts = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
    headerTexts.addView(TextView(this).apply {
      text = "ADM Browser"
      setTextColor(Color.rgb(245, 248, 247))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 19f)
      typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
      letterSpacing = -0.01f
    })
    val subText = TextView(this).apply {
      text = if (currentPageHost.isNotEmpty()) currentPageHost else "Fast private browsing"
      setTextColor(Color.rgb(139, 154, 151))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
      maxLines = 1
      ellipsize = TextUtils.TruncateAt.END
    }
    drawerSubtitle = subText
    headerTexts.addView(subText, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    header.addView(headerTexts, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
    val close = TextView(this).apply {
      text = "✕"
      contentDescription = "Close menu"
      gravity = Gravity.CENTER
      setTextColor(Color.rgb(200, 210, 207))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 16f)
      background = pressableBg(Color.rgb(11, 15, 16), Color.rgb(30, 41, 43), 20)
      setOnClickListener { closeDrawer() }
    }
    header.addView(close, LinearLayout.LayoutParams(dp(40), dp(40)))
    content.addView(header, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

    // --- Quick actions: 2 rows x 3 icon tiles
    val qaRows = listOf(
      listOf(
        Triple("＋", "New Tab", "newtab"),
        Triple("◐", if (incognitoVal) "Incognito On" else "Incognito", "incognito"),
        Triple("▭", if (desktopSite) "Desktop On" else "Desktop", "desktop")
      ),
      listOf(
        Triple("★", "Bookmark", "bookmark"),
        Triple("⌫", "Clear Data", "cleardata"),
        Triple(if (blocklistUpdating) "…" else "⟳", if (blocklistUpdating) "Updating" else "Update Lists", "update")
      )
    )
    for (rowTiles in qaRows) {
      val qaRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
      rowTiles.forEachIndexed { idx, tileDef ->
        val glyph = tileDef.first
        val label = tileDef.second
        val action = tileDef.third
        val accent: Int? = when (action) {
          "incognito" -> if (incognitoVal) Color.rgb(251, 191, 36) else null
          "desktop" -> if (desktopSite) Color.rgb(52, 211, 153) else null
          else -> null
        }
        val tile = LinearLayout(this).apply {
          orientation = LinearLayout.VERTICAL
          gravity = Gravity.CENTER
          setPadding(dp(4), dp(9), dp(4), dp(8))
          background = pressableBg(
            if (accent != null) Color.rgb(24, 34, 36) else Color.rgb(11, 15, 16),
            Color.rgb(30, 41, 43),
            12,
            accent ?: Color.rgb(30, 41, 43)
          )
          setOnClickListener {
            when (action) {
              "newtab" -> newNativeTab()
              "incognito" -> setIncognito(!incognitoVal)
              "desktop" -> setDesktopSite(!desktopSite)
              "bookmark" -> addCurrentBookmark()
              "cleardata" -> clearSiteData()
              "update" -> if (!blocklistUpdating) updateAdblockBlocklists()
            }
          }
        }
        tile.addView(TextView(this).apply {
          text = glyph
          gravity = Gravity.CENTER
          setTextColor(accent ?: Color.rgb(229, 234, 232))
          setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
          typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        tile.addView(TextView(this).apply {
          text = label
          gravity = Gravity.CENTER
          setTextColor(accent ?: Color.rgb(170, 183, 180))
          setTextSize(TypedValue.COMPLEX_UNIT_SP, 10f)
          maxLines = 1
          ellipsize = TextUtils.TruncateAt.END
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
          topMargin = dp(2)
        })
        qaRow.addView(tile, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
          if (idx < rowTiles.lastIndex) marginEnd = dp(6)
        })
      }
      content.addView(qaRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
        bottomMargin = dp(6)
      })
    }

    // --- Ad-Blocker card (near top)
    val card = LinearLayout(this).apply {
      orientation = LinearLayout.VERTICAL
      setPadding(dp(10), dp(8), dp(10), dp(8))
      background = roundedBg(Color.rgb(11, 15, 16), dp(14).toFloat(), Color.rgb(30, 41, 43))
    }
    content.addView(card, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
      topMargin = dp(4)
      bottomMargin = dp(4)
    })
    card.addView(makeRow("Ad-Blocker", if (shieldsOn) "Shields ON • ads & trackers blocked" else "Shields OFF • ads are loading", null, null), rowLp())
    card.addView(makeSwitchRowView("Block ads & trackers", "$blockedVal requests blocked", shieldsOn) { checked -> setShieldsEnabled(checked) }, rowLp())
    val statsRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
    statsRow.addView(
      makeStatTile("Blocked", String.format(java.util.Locale.US, "%,d", blockedVal), Color.rgb(52, 211, 153)),
      LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginEnd = dp(6) }
    )
    statsRow.addView(
      makeStatTile("Domains", if (blocklistCount > 0) String.format(java.util.Locale.US, "%,d", blocklistCount) else "—", Color.rgb(229, 234, 232)),
      LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
    )
    card.addView(statsRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
      topMargin = dp(4)
      bottomMargin = dp(6)
    })
    val siteAllowed = currentPageHost.isNotEmpty() && hostMatchesSet(currentPageHost, allowSet)
    val allowSwitch = makeSwitchRowView(
      "Allow ads on this site",
      if (currentPageHost.isNotEmpty()) currentPageHost else "Open a website to configure",
      siteAllowed
    ) { toggleAllowlistForCurrentSite() }
    if (currentPageHost.isEmpty()) {
      allowSwitch.isEnabled = false
      allowSwitch.alpha = 0.45f
    }
    card.addView(allowSwitch, rowLp())
    val blSub = when {
      blocklistUpdating -> "Updating blocklists…"
      blocklistUpdatedAt > 0L -> "Updated ${formatUpdatedAgo(blocklistUpdatedAt)}"
      blocklistCount > 0 -> "Filter lists ready"
      else -> "Tap Update Lists to fetch ad/tracker lists"
    }
    card.addView(makeRow("Filter lists", blSub, if (blocklistUpdating) "…" else "Update") { if (!blocklistUpdating) updateAdblockBlocklists() }, rowLp())
    card.addView(makeRow("Blocked requests", "Reset the blocked counter", "Reset") { resetBlockedCount() }, rowLp())

    // --- Tabs (collapsible: top 3 + Show all)
    addCollapsibleHeader(content, "Tabs", nativeTabs.size, drawerTabsExpanded) {
      drawerTabsExpanded = !drawerTabsExpanded
      populateDrawer(lastState)
    }
    if (nativeTabs.isEmpty()) {
      content.addView(makeRow("No open tabs", "Start browsing to open a tab", null, null), rowLp())
    } else {
      val tabLimit = if (drawerTabsExpanded) nativeTabs.size else minOf(3, nativeTabs.size)
      nativeTabs.forEachIndexed { idx, tab ->
        if (idx < tabLimit) {
          val tTitle = tab.title.ifBlank { hostOf(tab.url) }
          val active = idx == activeTabIndex
          val tSub = if (active) "Active • ${cleanUrlForDisplay(tab.url)}" else cleanUrlForDisplay(tab.url)
          content.addView(makeRow(tTitle, tSub, if (active) "●" else "Open") { switchToTab(idx) }, rowLp())
        }
      }
      if (nativeTabs.size > 3) {
        content.addView(makeShowAllButton(drawerTabsExpanded, nativeTabs.size) {
          drawerTabsExpanded = !drawerTabsExpanded
          populateDrawer(lastState)
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = dp(4) })
      }
    }
    addDivider(content)

    // --- Bookmarks (collapsible: top 3 + Show all)
    addCollapsibleHeader(content, "Bookmarks", bookmarks.size, drawerBookmarksExpanded) {
      drawerBookmarksExpanded = !drawerBookmarksExpanded
      populateDrawer(lastState)
    }
    if (drawerBookmarksExpanded) {
      content.addView(makeButton("＋ Bookmark this page", false) { addCurrentBookmark() }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
        bottomMargin = dp(5)
      })
    }
    if (bookmarks.isEmpty()) {
      content.addView(makeRow("No bookmarks yet", "Save pages to open them in ADM", null, null), rowLp())
    } else {
      val bmLimit = if (drawerBookmarksExpanded) minOf(bookmarks.size, 80) else minOf(3, bookmarks.size)
      bookmarks.forEachIndexed { idx, pair ->
        if (idx < bmLimit) {
          content.addView(makeRow(pair.second.ifBlank { hostOf(pair.first) }, hostOf(pair.first), "Open") { openUrlFromDrawer(pair.first) }, rowLp())
        }
      }
      if (bookmarks.size > 3) {
        content.addView(makeShowAllButton(drawerBookmarksExpanded, bookmarks.size) {
          drawerBookmarksExpanded = !drawerBookmarksExpanded
          populateDrawer(lastState)
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = dp(4) })
      }
    }
    addDivider(content)

    // --- History (collapsible: top 3 + Show all)
    addCollapsibleHeader(content, "History", history.size, drawerHistoryExpanded) {
      drawerHistoryExpanded = !drawerHistoryExpanded
      populateDrawer(lastState)
    }
    if (drawerHistoryExpanded) {
      content.addView(makeButton("Clear history", false) { clearHistory() }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
        bottomMargin = dp(5)
      })
    }
    if (history.isEmpty()) {
      content.addView(makeRow("No history yet", "Pages you visit appear here", null, null), rowLp())
    } else {
      val histLimit = if (drawerHistoryExpanded) minOf(history.size, 80) else minOf(3, history.size)
      history.forEachIndexed { idx, pair ->
        if (idx < histLimit) {
          content.addView(makeRow(pair.second.ifBlank { hostOf(pair.first) }, cleanUrlForDisplay(pair.first), "Open") { openUrlFromDrawer(pair.first) }, rowLp())
        }
      }
      if (history.size > 3) {
        content.addView(makeShowAllButton(drawerHistoryExpanded, history.size) {
          drawerHistoryExpanded = !drawerHistoryExpanded
          populateDrawer(lastState)
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = dp(4) })
      }
    }
    addDivider(content)

    // --- Capture filters (filter only; capture engine is untouched)
    addSectionHeader(content, "What to Capture", topDp = 12)
    val captureLabels = mapOf(
      "video" to "Video streams",
      "audio" to "Audio",
      "documents" to "Documents & archives",
      "subtitles" to "Subtitles",
      "torrents" to "Torrents"
    )
    for (key in CAPTURE_KEYS) {
      addSwitchRow(content, captureLabels[key] ?: key, "Show in captured media sheet", capturePrefs[key] ?: true) { checked -> setCapturePref(key, checked) }
    }
  }

  private fun hideKeyboard() {
    try {
      val imm = getSystemService(android.content.Context.INPUT_METHOD_SERVICE) as? android.view.inputmethod.InputMethodManager
      imm?.hideSoftInputFromWindow(urlInput?.windowToken, 0)
    } catch (_: Exception) {
    }
  }

  private fun navigateWebView(url: String) {
    val wv = activeWebView ?: findWebView(window.decorView)
    if (wv == null) {
      toast("Browser is not ready yet")
      return
    }
    activeWebView = wv
    try {
      wv.loadUrl(url)
    } catch (t: Throwable) {
      Log.w(tag, "[browser] navigate failed: ${t.message}")
      toast("Cannot open URL")
    }
  }

  private fun goBackToAdm() {
    closeDrawer()
    hideKeyboard()
    val target = lastLocalUiUrl.ifBlank { "http://tauri.localhost/" }
    navigateWebView(target)
  }

  private fun resolveOmniboxInput(raw: String): String {
    val lower = raw.lowercase()
    if (lower.startsWith("http://") || lower.startsWith("https://") || lower.startsWith("magnet:")) return raw
    if (!raw.contains(' ') && !raw.contains('\n')) {
      if (raw.contains('.') || lower.startsWith("localhost")) {
        return if (lower.startsWith("localhost")) "http://$raw" else "https://$raw"
      }
    }
    val encoded = URLEncoder.encode(raw, "UTF-8").replace("+", "%20")
    return "https://www.google.com/search?q=$encoded"
  }

  private fun navigateFromOmnibox() {
    val raw = urlInput?.text?.toString()?.trim() ?: return
    if (raw.isEmpty()) return
    val target = resolveOmniboxInput(raw)
    try {
      urlInput?.clearFocus()
    } catch (_: Exception) {
    }
    hideKeyboard()
    if (target.startsWith("magnet:", ignoreCase = true)) {
      openTorrentInAdm(target)
      return
    }
    navigateWebView(target)
  }

  private fun toggleReloadStop() {
    val wv = activeWebView ?: findWebView(window.decorView) ?: return
    if (isLoading) {
      try {
        wv.stopLoading()
      } catch (_: Exception) {
      }
      isLoading = false
      mainHandler.post {
        reloadButton?.text = "↻"
        progressStrip?.visibility = View.GONE
      }
    } else {
      try {
        wv.reload()
      } catch (_: Exception) {
      }
    }
  }

  private fun reloadActiveWebViewIfExternal() {
    if (currentPageIsLocalUi) return
    val wv = activeWebView ?: findWebView(window.decorView) ?: return
    try {
      wv.reload()
    } catch (_: Exception) {
    }
  }

  private fun setShieldsEnabled(enabled: Boolean) {
    shieldsEnabled = enabled
    updateShieldUi()
    bridgeExecutor.execute {
      val obj = bridgeRequestJson("/browser/shields", mapOf("enabled" to if (enabled) "1" else "0"))
      mainHandler.post {
        if (obj != null) {
          applyBrowserState(obj)
          toast(if (shieldsEnabled) "Shields ON" else "Shields OFF")
          if (drawerOpen) populateDrawer(lastState)
          reloadActiveWebViewIfExternal()
        } else {
          toast("Could not update shields")
          refreshBrowserStateAsync(true)
        }
      }
    }
  }

  private fun showShieldQuickInfo() {
    val host = currentPageHost.ifEmpty { "No site loaded" }
    val allowed = currentPageHost.isNotEmpty() && hostMatchesSet(currentPageHost, allowlist)
    val count = blockedCount.get().coerceAtLeast(0L)
    val msg = buildString {
      append("Shields: ").append(if (shieldsEnabled) "ON" else "OFF").append("\n")
      append("Blocked: ").append(count).append(" requests\n")
      append("Blocklist: ").append(String.format(java.util.Locale.US, "%,d", blocklistCount.coerceAtLeast(0))).append(" domains\n")
      append("Site: ").append(host).append("\n")
      if (currentPageHost.isNotEmpty()) {
        append("Allowlist: ").append(if (allowed) "allowed on this site" else "blocking on this site")
      }
    }
    try {
      AlertDialog.Builder(this)
        .setTitle("ADM Shields")
        .setMessage(msg)
        .setPositiveButton(if (shieldsEnabled) "Turn off" else "Turn on") { _, _ -> setShieldsEnabled(!shieldsEnabled) }
        .setNeutralButton(if (allowed) "Block here" else "Allow here") { _, _ -> toggleAllowlistForCurrentSite() }
        .setNegativeButton("Close", null)
        .show()
    } catch (_: Exception) {
    }
  }

  private fun toggleAllowlistForCurrentSite() {
    val host = currentPageHost.trim().lowercase()
    if (host.isEmpty()) {
      toast("Open a website first")
      return
    }
    bridgeExecutor.execute {
      val obj = bridgeRequestJson("/browser/allowlist", mapOf("host" to host))
      mainHandler.post {
        if (obj != null) {
          applyBrowserState(obj)
          val nowAllowed = hostMatchesSet(host, allowlist)
          toast(if (nowAllowed) "Ads allowed on $host" else "Ads blocked on $host")
          if (drawerOpen) populateDrawer(lastState)
          reloadActiveWebViewIfExternal()
        } else {
          toast("Could not update site allowlist")
          refreshBrowserStateAsync(true)
        }
      }
    }
  }

  private fun resetBlockedCount() {
    blockedCount.set(0L)
    updateShieldUi()
    bridgeExecutor.execute {
      val obj = bridgeRequestJson("/browser/reset_blocked")
      mainHandler.post {
        if (obj != null) {
          applyBrowserState(obj)
          if (drawerOpen) populateDrawer(lastState)
          toast("Blocked counter reset")
        } else {
          refreshBrowserStateAsync(true)
        }
      }
    }
  }

  private fun setIncognito(enabled: Boolean) {
    bridgeExecutor.execute {
      val obj = bridgeRequestJson("/browser/incognito", mapOf("enabled" to if (enabled) "1" else "0"))
      mainHandler.post {
        if (obj != null) {
          applyBrowserState(obj)
          incognitoMode = enabled
          applyIncognitoMode(activeWebView ?: findWebView(window.decorView))
          toast(if (enabled) "Private mode ON" else "Private mode OFF")
          if (drawerOpen) populateDrawer(lastState)
        } else {
          toast("Could not update private mode")
          refreshBrowserStateAsync(true)
        }
      }
    }
  }

  private fun applyDesktopMode(enabled: Boolean) {
    val wv = activeWebView ?: findWebView(window.decorView) ?: return
    try {
      val settings = wv.settings
      if (enabled) {
        settings.userAgentString = DESKTOP_UA
        settings.useWideViewPort = true
        settings.loadWithOverviewMode = true
      } else {
        settings.userAgentString = WebSettings.getDefaultUserAgent(this)
        settings.useWideViewPort = false
        settings.loadWithOverviewMode = false
      }
      wv.reload()
      Log.i(tag, "[browser] desktopMode=$enabled")
    } catch (t: Throwable) {
      Log.w(tag, "[browser] desktopMode error: ${t.message}")
    }
  }

  private fun setDesktopSite(enabled: Boolean) {
    desktopSite = enabled
    applyDesktopMode(enabled)
    toast(if (enabled) "Desktop site requested" else "Mobile site restored")
    if (drawerOpen) populateDrawer(lastState)
  }

  private fun addCurrentBookmark() {
    val url = currentUrl.trim()
    if (url.isEmpty() || currentPageIsLocalUi || !(url.startsWith("http://") || url.startsWith("https://"))) {
      toast("Open a web page first")
      return
    }
    val title = currentTitle.ifBlank { hostOf(url) }
    bridgeExecutor.execute {
      val obj = bridgeRequestJson("/browser/bookmark", mapOf("url" to url, "title" to title))
      mainHandler.post {
        if (obj != null) {
          applyBrowserState(obj)
          toast("Bookmark added")
          if (drawerOpen) populateDrawer(lastState)
        } else {
          toast("Could not add bookmark")
        }
      }
    }
  }

  private fun clearHistory() {
    bridgeExecutor.execute {
      val obj = bridgeRequestJson("/browser/history_clear")
      mainHandler.post {
        if (obj != null) {
          applyBrowserState(obj)
          lastRecordedHistoryUrl = ""
          toast("History cleared")
          if (drawerOpen) populateDrawer(lastState)
        } else {
          toast("Could not clear history")
        }
      }
    }
  }

  private fun clearSiteData() {
    try {
      val cm = CookieManager.getInstance()
      cm?.removeAllCookies(null)
      cm?.flush()
      WebStorage.getInstance().deleteAllData()
      (activeWebView ?: findWebView(window.decorView))?.clearCache(true)
      toast("Cookies & site data cleared")
    } catch (_: Throwable) {
      toast("Could not clear site data")
    }
  }

  private fun setCapturePref(key: String, enabled: Boolean) {
    capturePrefs[key] = enabled
    persistCapturePrefs()
    val arr = try {
      JSONArray(lastCapturedJson)
    } catch (_: Exception) {
      JSONArray()
    }
    updateCapturedBadge(countEnabledCaptures(arr))
  }

  private fun openUrlFromDrawer(url: String) {
    if (!(url.startsWith("http://") || url.startsWith("https://"))) {
      toast("Unsupported link")
      return
    }
    closeDrawer()
    navigateWebView(url)
  }

  private fun syncActiveTab(url: String, title: String) {
    if (url.isEmpty() || !(url.startsWith("http://") || url.startsWith("https://"))) return
    if (activeTabIndex in nativeTabs.indices) {
      val tab = nativeTabs[activeTabIndex]
      tab.url = url
      if (title.isNotBlank()) tab.title = title
    } else {
      nativeTabs.add(NativeTab(url, title.ifBlank { hostOf(url) }))
      activeTabIndex = nativeTabs.lastIndex
    }
    persistTabs()
  }

  private fun newNativeTab() {
    val home = lastLocalUiUrl.ifBlank { "http://tauri.localhost/" }
    nativeTabs.add(NativeTab(home, "New Tab"))
    activeTabIndex = nativeTabs.lastIndex
    persistTabs()
    closeDrawer()
    navigateWebView(home)
  }

  private fun switchToTab(index: Int) {
    if (index !in nativeTabs.indices) return
    activeTabIndex = index
    persistTabs()
    val target = nativeTabs[index].url
    closeDrawer()
    navigateWebView(target)
  }

  private fun loadNativeTabs() {
    try {
      val sp = getSharedPreferences(PREFS, android.content.Context.MODE_PRIVATE)
      val raw = sp.getString("tabs_json", null)
      nativeTabs.clear()
      if (!raw.isNullOrEmpty()) {
        val arr = JSONArray(raw)
        for (i in 0 until arr.length()) {
          val o = arr.optJSONObject(i) ?: continue
          val u = o.optString("url", "")
          if (u.isNotEmpty()) nativeTabs.add(NativeTab(u, o.optString("title", "")))
        }
      }
      activeTabIndex = if (nativeTabs.isEmpty()) -1 else sp.getInt("active_tab", 0).coerceIn(0, nativeTabs.lastIndex)
    } catch (_: Exception) {
      activeTabIndex = -1
    }
  }

  private fun persistTabs() {
    try {
      val arr = JSONArray()
      for (t in nativeTabs) {
        arr.put(JSONObject().put("url", t.url).put("title", t.title))
      }
      getSharedPreferences(PREFS, android.content.Context.MODE_PRIVATE).edit()
        .putString("tabs_json", arr.toString())
        .putInt("active_tab", activeTabIndex)
        .apply()
    } catch (_: Exception) {
    }
  }

  private fun loadCapturePrefs() {
    try {
      val sp = getSharedPreferences(PREFS, android.content.Context.MODE_PRIVATE)
      for (k in CAPTURE_KEYS) capturePrefs[k] = sp.getBoolean("capture_$k", true)
    } catch (_: Exception) {
      for (k in CAPTURE_KEYS) capturePrefs[k] = true
    }
  }

  private fun persistCapturePrefs() {
    try {
      val e = getSharedPreferences(PREFS, android.content.Context.MODE_PRIVATE).edit()
      for ((k, v) in capturePrefs) e.putBoolean("capture_$k", v)
      e.apply()
    } catch (_: Exception) {
    }
  }

  private fun recordHistory(url: String, title: String) {
    if (incognitoMode || currentPageIsLocalUi) return
    if (isBlockedOrAdHistoryUrl(url)) return
    if (url == lastRecordedHistoryUrl) return
    lastRecordedHistoryUrl = url
    bridgeExecutor.execute {
      bridgeRequestJson("/browser/history_add", mapOf("url" to url, "title" to title))
    }
  }

  private fun jumpToAdmView(view: String) {
    pendingCapturedItemJson = null
    pendingViewAction = view
    pendingDispatchActive = false
    closeDrawer()
    hideKeyboard()
    if (currentPageIsLocalUi) {
      dispatchPendingReactAction()
    } else {
      val target = lastLocalUiUrl.ifBlank { "http://tauri.localhost/" }
      navigateWebView(target)
    }
  }

  // Magnet / .torrent clicks must switch to ADM and open the pre-filled
  // AddDownloadModal (name / location / Add or Start). Never auto-download.
  private fun openTorrentInAdm(rawUrl: String) {
    val url = rawUrl.trim()
    if (url.isEmpty()) return
    val isMagnet = url.startsWith("magnet:", ignoreCase = true)
    var name = "Torrent Download"
    if (!isMagnet) {
      try {
        val tail = url.substringBefore('?').substringBefore('#').substringAfterLast('/')
        if (tail.isNotBlank()) name = java.net.URLDecoder.decode(tail, "UTF-8")
      } catch (_: Exception) {
      }
    }
    val host = try {
      if (isMagnet) "magnet" else hostOf(url)
    } catch (_: Exception) {
      ""
    }
    val item = JSONObject()
      .put("url", url)
      .put("kind", "torrent")
      .put("filename", name)
      .put("host", host)
      .put("headers", JSONObject())
    requestOpenCapturedItem(item.toString())
  }

  private fun requestOpenCapturedItem(itemJson: String) {
    pendingViewAction = null
    pendingCapturedItemJson = itemJson
    pendingDispatchActive = false
    closeDrawer()
    if (currentPageIsLocalUi) {
      dispatchPendingReactAction()
    } else {
      val target = lastLocalUiUrl.ifBlank { "http://tauri.localhost/" }
      navigateWebView(target)
    }
  }

  private fun dispatchPendingReactAction() {
    if (pendingDispatchActive) return
    if (pendingViewAction == null && pendingCapturedItemJson == null) return
    if (!currentPageIsLocalUi) return
    val wv = activeWebView ?: findWebView(window.decorView) ?: return
    pendingDispatchActive = true
    var attempts = 0
    val task = object : Runnable {
      override fun run() {
        val self = this
        val action = pendingViewAction
        val item = pendingCapturedItemJson
        if (action == null && item == null) {
          pendingDispatchActive = false
          return
        }
        if (!currentPageIsLocalUi) {
          pendingDispatchActive = false
          return
        }
        val js = if (item != null) {
          val q = JSONObject.quote(item)
          "(function(){try{if(window.__admOpenCapturedItem){window.__admOpenCapturedItem(JSON.parse($q));return true;}}catch(e){}return false;})()"
        } else {
          val q = JSONObject.quote(action ?: "")
          "(function(){try{if(window.__admSetView){window.__admSetView($q);return true;}}catch(e){}return false;})()"
        }
        try {
          wv.evaluateJavascript(js) { result ->
            val ok = result != null && result.contains("true")
            if (ok) {
              if (item != null) pendingCapturedItemJson = null else pendingViewAction = null
              if (pendingViewAction == null && pendingCapturedItemJson == null) {
                pendingDispatchActive = false
              } else {
                mainHandler.postDelayed(self, 120L)
              }
            } else {
              attempts += 1
              if (attempts < 40) {
                mainHandler.postDelayed(self, 250L)
              } else {
                pendingDispatchActive = false
                Log.w(tag, "[browser] pending UI action timed out")
                toast("ADM screen is still loading — try again")
              }
            }
          }
        } catch (_: Throwable) {
          attempts += 1
          if (attempts < 40) {
            mainHandler.postDelayed(self, 250L)
          } else {
            pendingDispatchActive = false
          }
        }
      }
    }
    mainHandler.post(task)
  }

  private fun openCapturedSheet() {
    bridgeExecutor.execute {
      val json = fetchCapturedListJson()
      mainHandler.post {
        lastCapturedJson = json
        val arr = try {
          JSONArray(json)
        } catch (_: Exception) {
          JSONArray()
        }
        updateCapturedBadge(countEnabledCaptures(arr))
        showCapturedSheet(arr)
      }
    }
  }

  private fun makeCapturedRow(obj: JSONObject, onDownload: () -> Unit): LinearLayout {
    val url = obj.optString("url", "")
    val kind = obj.optString("kind", "unknown")
    val filename = obj.optString("filename", "").ifBlank {
      val tail = url.substringAfterLast('/').substringBefore('?')
      if (tail.isNotBlank() && !url.startsWith("magnet:", ignoreCase = true)) tail else "Captured media"
    }
    val hostRaw = obj.optString("host", "").trim()
    val host = if (hostRaw.isNotEmpty() && !hostRaw.equals("null", ignoreCase = true)) hostRaw else if (url.startsWith("magnet:", ignoreCase = true)) "magnet" else hostOf(url)
    val size = obj.optLong("sizeBytes", 0L)
    val qualityRaw = obj.optString("quality", "").trim()
    val quality = if (qualityRaw.equals("null", ignoreCase = true)) "" else qualityRaw
    val meta = buildString {
      append(kind.uppercase())
      if (quality.isNotBlank()) append(" • ").append(quality)
      if (host.isNotBlank()) append(" • ").append(host)
      if (size > 0L) append(" • ").append(formatBytesCompact(size))
    }
    val row = LinearLayout(this).apply {
      orientation = LinearLayout.HORIZONTAL
      gravity = Gravity.CENTER_VERTICAL
      setPadding(dp(10), dp(9), dp(10), dp(9))
      background = roundedBg(Color.rgb(28, 28, 28), dp(12).toFloat(), Color.rgb(48, 48, 48))
    }
    val texts = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
    texts.addView(TextView(this).apply {
      text = filename
      setTextColor(Color.rgb(245, 245, 245))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
      typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
      maxLines = 1
      ellipsize = TextUtils.TruncateAt.END
    }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    texts.addView(TextView(this).apply {
      text = meta
      setTextColor(Color.rgb(156, 163, 175))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 11f)
      maxLines = 1
      ellipsize = TextUtils.TruncateAt.END
    }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    row.addView(texts, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
    val isTorrent = kind.equals("torrent", ignoreCase = true) || url.startsWith("magnet:", ignoreCase = true)
    val action = TextView(this).apply {
      text = if (isTorrent) "Add Torrent" else "Download"
      gravity = Gravity.CENTER
      setTextColor(if (isTorrent) Color.rgb(216, 180, 254) else Color.rgb(6, 20, 15))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f)
      typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
      setPadding(dp(10), dp(7), dp(10), dp(7))
      background = pressableBg(
        if (isTorrent) Color.rgb(76, 29, 149) else Color.rgb(16, 185, 129),
        if (isTorrent) Color.rgb(109, 40, 217) else Color.rgb(52, 211, 153),
        10
      )
      setOnClickListener { onDownload() }
    }
    row.addView(action, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
      marginStart = dp(8)
    })
    return row
  }

  private fun showCapturedSheet(arr: JSONArray) {
    val enabledItems = ArrayList<JSONObject>()
    for (i in 0 until arr.length()) {
      val o = arr.optJSONObject(i) ?: continue
      if (capturePrefs[itemKindBucket(o.optString("kind", "unknown"))] ?: true) enabledItems.add(o)
    }
    val dialog = Dialog(this)
    try {
      dialog.requestWindowFeature(Window.FEATURE_NO_TITLE)
    } catch (_: Exception) {
    }
    val root = LinearLayout(this).apply {
      orientation = LinearLayout.VERTICAL
      background = GradientDrawable().apply {
        shape = GradientDrawable.RECTANGLE
        setColor(Color.rgb(20, 20, 20))
        val r = dp(18).toFloat()
        cornerRadii = floatArrayOf(r, r, r, r, 0f, 0f, 0f, 0f)
      }
      setPadding(dp(16), dp(14), dp(16), dp(16) + systemInsetBottom)
    }
    val header = LinearLayout(this).apply {
      orientation = LinearLayout.HORIZONTAL
      gravity = Gravity.CENTER_VERTICAL
      setPadding(0, 0, 0, dp(8))
    }
    header.addView(TextView(this).apply {
      text = "Captured Media (${enabledItems.size})"
      setTextColor(Color.WHITE)
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 16f)
      typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
    }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
    if (arr.length() > 0) {
      val clearBtn = TextView(this).apply {
        text = "Clear"
        setTextColor(Color.rgb(248, 113, 113))
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
        typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
        setPadding(dp(10), dp(8), dp(10), dp(8))
        background = pressableBg(Color.TRANSPARENT, Color.rgb(40, 26, 26), 10)
        setOnClickListener {
          try {
            dialog.dismiss()
          } catch (_: Exception) {
          }
          AdmJsBridge().clearCaptured()
          mainHandler.postDelayed({
            refreshCapturedBadgeAsync()
            toast("Captured media cleared")
          }, 250L)
        }
      }
      header.addView(clearBtn, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }
    val closeBtn = TextView(this).apply {
      text = "✕"
      contentDescription = "Close captured media"
      gravity = Gravity.CENTER
      setTextColor(Color.rgb(209, 213, 219))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 17f)
      setPadding(dp(9), dp(6), dp(9), dp(6))
      setOnClickListener {
        try {
          dialog.dismiss()
        } catch (_: Exception) {
        }
      }
    }
    header.addView(closeBtn, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    root.addView(header, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

    val scroll = ScrollView(this).apply {
      clipToPadding = false
      setBackgroundColor(Color.TRANSPARENT)
    }
    val list = LinearLayout(this).apply {
      orientation = LinearLayout.VERTICAL
      setPadding(0, 0, 0, dp(4))
    }
    if (enabledItems.isEmpty()) {
      list.addView(TextView(this).apply {
        text = if (arr.length() == 0) {
          "No captured media yet.\nPlay or browse a video, audio track, document, or torrent link and it will show up here."
        } else {
          "All captured item types are hidden by your Capture filters."
        }
        setTextColor(Color.rgb(156, 163, 175))
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
        setPadding(dp(4), dp(22), dp(4), dp(22))
        gravity = Gravity.CENTER
        typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.NORMAL)
      }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    } else {
      for (obj in enabledItems) {
        list.addView(makeCapturedRow(obj) {
          try {
            dialog.dismiss()
          } catch (_: Exception) {
          }
          requestOpenCapturedItem(obj.toString())
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
          bottomMargin = dp(6)
        })
      }
    }
    scroll.addView(list)
    val maxH = minOf(dp(440), (resources.displayMetrics.heightPixels * 0.62f).toInt().coerceAtLeast(dp(180)))
    root.addView(scroll, LinearLayout.LayoutParams(
      ViewGroup.LayoutParams.MATCH_PARENT,
      if (enabledItems.isEmpty()) ViewGroup.LayoutParams.WRAP_CONTENT else maxH
    ))
    dialog.setContentView(root)
    dialog.setCanceledOnTouchOutside(true)
    dialog.show()
    try {
      val w = dialog.window
      if (w != null) {
        w.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        w.setGravity(Gravity.BOTTOM)
        w.setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
      }
    } catch (_: Exception) {
    }
  }

  inner class AdmJsBridge {
    private fun trusted(action: String): Boolean {
      if (isTrustedBridgeCaller()) return true
      Log.w(tag, "[security] blocked $action from untrusted web origin")
      return false
    }

    @JavascriptInterface
    fun getCapturedListJson(): String {
      if (!trusted("getCapturedListJson")) return "[]"
      return fetchCapturedListJson()
    }

    @JavascriptInterface
    fun clearCaptured() {
      if (!trusted("clearCaptured")) return
      synchronized(seenMedia) { seenMedia.clear() }
      synchronized(sniffCache) { sniffCache.clear() }
      synchronized(negativeSegmentPrefixes) { negativeSegmentPrefixes.clear() }
      captureExecutor.execute { clearBridgeCaptured() }
      lastCapturedJson = "[]"
      pendingCapturedListJson = "[]"
      mainHandler.post { updateCapturedBadge(0) }
    }

    @JavascriptInterface
    fun reportShieldBlocked() {
      if (!trusted("reportShieldBlocked")) return
      this@MainActivity.reportShieldBlocked()
    }

    @JavascriptInterface
    fun reportCaptured(
      url: String,
      referer: String?,
      origin: String?,
      ua: String?,
      cookie: String?,
      ct: String?,
      title: String?
    ) {
      if (!trusted("reportCaptured")) return
      captureExecutor.execute {
        try {
          sendToBridge(url, referer, origin, ua, cookie, ct?.takeIf { it.isNotEmpty() }, null, null, title?.take(200)?.takeIf { it.isNotEmpty() })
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
      if (!trusted("triggerDownload")) return false
      val trimmedUrl = url.trim()
      val lowUrl = trimmedUrl.lowercase()
      if (!lowUrl.startsWith("http://") && !lowUrl.startsWith("https://") && !lowUrl.startsWith("magnet:")) {
        Log.w(tag, "[capture] rejected unsupported triggerDownload scheme: ${shortUrl(trimmedUrl)}")
        return false
      }
      if (lowUrl.startsWith("magnet:") || lowUrl.substringBefore('?').substringBefore('#').endsWith(".torrent")) {
        this@MainActivity.openTorrentInAdm(trimmedUrl)
        return true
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
            mainHandler.post {
              pendingDlResultReqId = reqId
              pendingDlResultOk = ok
              flushPendingLocalUiCallbacks()
            }
          }
        }
      }
      return true
    }

    @JavascriptInterface
    fun logPillCount(count: Int) {
      if (!trusted("logPillCount")) return
      Log.i(tag, "[capture] pill updated count=$count")
    }

    @JavascriptInterface
    fun openFile(pathOrUri: String): Boolean {
      if (!trusted("openFile")) return false
      return openCompletedFile(pathOrUri)
    }

    @JavascriptInterface
    fun setDesktopMode(enabled: Boolean) {
      if (!trusted("setDesktopMode")) return
      mainHandler.post {
        desktopSite = enabled
        applyDesktopMode(enabled)
      }
    }

    @JavascriptInterface
    fun pickFolder(): String {
      if (!trusted("pickFolder")) return ""
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        try {
          val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
            putExtra("android.content.extra.SHOW_ADVANCED", true)
          }
          val requestCode = 47832
          mainHandler.post {
            try {
              this@MainActivity.startActivityForResult(intent, requestCode)
            } catch (_: Exception) {}
          }
          return "pending"
        } catch (e: Exception) {
          Log.w(tag, "[folder] pickFolder failed: ${e.message}")
        }
      }
      return ""
    }

    @JavascriptInterface
    fun startQrScan(): String {
      if (!trusted("startQrScan")) return ""
      // Try explicit ZXing scanner first
      val intent = Intent("com.google.zxing.client.android.SCAN").apply {
        putExtra("SCAN_FORMATS", "QR_CODE")
        addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP)
      }
      val requestCode = 47833
      mainHandler.post {
        try {
          startActivityForResult(intent, requestCode)
        } catch (_: Exception) {
          // If ZXing is not installed, try a generic barcode scanner intent
          try {
            val genericIntent = Intent(Intent.ACTION_SCAN).apply {
              putExtra("SCAN_MODE", "QR_MODE")
            }
            startActivityForResult(genericIntent, requestCode)
          } catch (e: Exception) {
            Log.w(tag, "[qr] startQrScan failed: ${e.message}")
          }
        }
      }
      return "pending"
    }

    @JavascriptInterface
    fun resolveFolderUri(uriString: String): String {
      if (!trusted("resolveFolderUri")) return ""
      return try {
        val uri = Uri.parse(uriString)
        contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
        uri.toString()
      } catch (e: Exception) {
        Log.w(tag, "[folder] resolveFolderUri failed: ${e.message}")
        ""
      }
    }

    @JavascriptInterface
    fun importTransferTree(treeUri: String, stagingDir: String): String {
      if (!trusted("importTransferTree")) return "error: blocked"
      return try {
        val tree = DocumentFile.fromTreeUri(this@MainActivity, Uri.parse(treeUri))
          ?: return "error: cannot open destination folder"
        if (!tree.exists() || !tree.isDirectory) return "error: destination folder is not accessible"
        if (!tree.canWrite()) return "error: destination folder is read-only"
        val root = File(stagingDir)
        if (!root.exists() || !root.isDirectory) return "error: staging folder is missing"
        var copied = 0
        fun uniqueName(dir: DocumentFile, name: String): String {
          if (dir.findFile(name) == null) return name
          val dot = name.lastIndexOf('.')
          val stem = if (dot > 0) name.substring(0, dot) else name
          val ext = if (dot > 0) name.substring(dot) else ""
          var idx = 1
          while (idx < 5000) {
            val candidate = "$stem ($idx)$ext"
            if (dir.findFile(candidate) == null) return candidate
            idx++
          }
          return "$stem (${System.currentTimeMillis()})$ext"
        }
        fun copyDir(src: File, dst: DocumentFile) {
          val children = src.listFiles() ?: return
          for (f in children) {
            if (f.isDirectory) {
              val existing = dst.findFile(f.name)
              val sub = if (existing != null && existing.isDirectory) existing else dst.createDirectory(f.name)
              if (sub == null) throw RuntimeException("cannot create folder ${f.name}")
              copyDir(f, sub)
            } else if (f.isFile) {
              val targetName = uniqueName(dst, f.name)
              val ext = f.extension.lowercase()
              val mime = if (ext.isEmpty()) "application/octet-stream" else (MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream")
              val doc = dst.createFile(mime, targetName) ?: throw RuntimeException("cannot create file $targetName")
              try {
                if (doc.name != targetName) {
                  try { DocumentsContract.renameDocument(contentResolver, doc.uri, targetName) } catch (_: Exception) {}
                }
                val out = contentResolver.openOutputStream(doc.uri, "w") ?: throw RuntimeException("cannot open $targetName for writing")
                out.use { o -> f.inputStream().use { i -> i.copyTo(o) } }
              } catch (t: Throwable) {
                try { doc.delete() } catch (_: Exception) {}
                throw t
              }
              copied++
            }
          }
        }
        copyDir(root, tree)
        "ok:$copied"
      } catch (t: Throwable) {
        Log.w(tag, "[transfer] importTransferTree failed: ${t.javaClass.simpleName}: ${t.message}")
        "error: ${t.message ?: "could not save files"}"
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
    cookie: String?,
    extraHeaders: Map<String, String>? = null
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
      // Forward the WebView's own request headers (Accept, Sec-Fetch-*,
      // Referer/Origin/User-Agent/Cookie) so disguised manifests are served
      // the same response the player receives instead of a generic rejection.
      if (extraHeaders != null) {
        for ((k, v) in extraHeaders) {
          val kl = k.lowercase()
          if (v.isNotEmpty() && (kl == "referer" || kl == "origin" || kl == "user-agent" ||
              kl == "accept" || kl == "cookie" || kl.startsWith("sec-fetch-"))) {
            setRequestProperty(k, v)
          }
        }
      }
    }
  }

  private fun sanitizeBodyPreview(bytes: ByteArray, maxChars: Int = 80): String {
    if (bytes.isEmpty()) return "-"
    val text = try {
      String(bytes, 0, minOf(bytes.size, 2048), Charsets.UTF_8)
    } catch (_: Exception) {
      return "-"
    }
    val sb = StringBuilder(minOf(maxChars, text.length))
    for (ch in text) {
      if (sb.length >= maxChars) break
      if (ch == '\r' || ch == '\n' || ch == '\t') {
        if (sb.isNotEmpty() && sb[sb.length - 1] != ' ') sb.append(' ')
        continue
      }
      if (ch.code < 0x20 || ch.code == 0x7F) continue
      sb.append(ch)
    }
    val out = sb.toString().trim()
    return if (out.isEmpty()) "-" else out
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
    accept: String?,
    extraHeaders: Map<String, String>? = null
  ) {
    val direct = looksLikeMediaUrl(url)
    val probe = !direct && isExtensionlessProbeCandidate(url, accept)
    if (!direct && !probe) return
    val lowUrl = url.lowercase()
    val lowPath = lowUrl.substringBefore('?').substringBefore('#')
    // Cheap pre-filters BEFORE spawning sniffExecutor: never probe images,
    // static assets, numbered segments or known HLS/DASH segment files.
    if (!direct && (imageAssetRegex.containsMatchIn(lowPath) ||
        staticProbeSkipRegex.containsMatchIn(lowPath) ||
        disguisedNumberedSegmentRegex.containsMatchIn(lowPath) ||
        segmentPathRegex.containsMatchIn(lowPath))) return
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
        conn = openSniffConnection(url, true, referer, origin, ua, cookie, extraHeaders)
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
          conn = openSniffConnection(url, false, referer, origin, ua, cookie, extraHeaders)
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
        // Magic byte detection for extensionless MP4/WebM on octet-stream or unknown CT
        val isMp4Magic = !isHls && !isDash && !isVideo && !isAudio && isMediaMagicBytes(bodyBytes)
        val extraOctetDiag = if ((ct.contains("octet-stream") || ct.isEmpty()) && !isHls && !isDash) {
          " head16=${formatHeadPreview(bodyBytes)} magicMp4=$isMp4Magic"
        } else {
          ""
        }
        Log.i(tag, "[capture] sniff result status=$status ct=${if (ct.isEmpty()) "-" else ct} ce=${if (ce.isEmpty()) "-" else ce} bytes=$readTotal hls=$isHls dash=$isDash mp4Magic=$isMp4Magic$extraOctetDiag ${shortUrl(url)}")

        val isManifestHintUrl = lowUrl.contains("master") || lowUrl.contains("playlist") ||
          lowUrl.contains("/hls/") || lowUrl.contains("/m3/")
        val sniffMediaDetected = isHls || isDash || isVideo || isAudio || isPdf || isMp4Magic
        if ((readTotal <= 256 && ct.contains("text/html")) || (isManifestHintUrl && !sniffMediaDetected)) {
          Log.i(tag, "[capture] sniff preview ct=${if (ct.isEmpty()) "-" else ct} bytes=$readTotal preview=${sanitizeBodyPreview(bodyBytes)} ${shortUrl(url)}")
        }

        val isImage = ct.startsWith("image/") || imageAssetRegex.containsMatchIn(lowUrl)
        if (isImage) {
          Log.i(tag, "[capture] sniff skip reason=image status=$status ct=$ct ${shortUrl(url)}")
          return@execute
        }
        // Reject tiny non-manifest responses unless magic bytes prove the payload
        // is a manifest (#EXTM3U / <MPD) or real media container (ftyp / EBML).
        val manifestMagic = trimmedHead.startsWith("#EXTM3U") || trimmedHead.startsWith("<MPD") || trimmedHead.contains("<MPD")
        val strongMediaMagic = manifestMagic || isMediaMagicBytes(bodyBytes)
        if (totalSize != null && totalSize in 1 until 50_000L && !strongMediaMagic) {
          Log.i(tag, "[capture] sniff skip reason=tiny_non_manifest status=$status ct=$ct size=$totalSize ${shortUrl(url)}")
          return@execute
        }
        if ((isVideo || isAudio) && totalSize != null && totalSize in 1 until 100_000L && !strongMediaMagic) {
          Log.i(tag, "[capture] sniff skip reason=small_direct_media status=$status ct=$ct size=$totalSize ${shortUrl(url)}")
          return@execute
        }

        if (isHls || isDash || isVideo || isAudio || isPdf || isMp4Magic) {
          if (isHls || isDash) manifestCapturedOnPage = true
          val effectiveCt = when {
            isHls && !ct.contains("mpegurl") -> "application/vnd.apple.mpegurl"
            isDash && !ct.contains("dash+xml") -> "application/dash+xml"
            isMp4Magic && (ct.contains("octet-stream") || ct.isEmpty()) -> "video/mp4"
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
          // Blocking order is intentional: allowlist → ad/tracker block (non-main-frame)
          // → existing media capture/sniff logic. Main-frame navigations are handled in
          // handleOverrideUrl so video/document navigations keep their normal flow.
          if (!request.isForMainFrame && isShieldsActiveForCurrentSite() && isBlockedAdHost(u)) {
            reportShieldBlocked()
            Log.d(tag, "[shield] blocked request (${shortUrl(u)})")
            return WebResourceResponse("text/plain", "utf-8", ByteArrayInputStream(ByteArray(0)))
          }
          val hdrs = request.requestHeaders
          val cmCookie = try { CookieManager.getInstance()?.getCookie(u) } catch (_: Exception) { null }
          val headerCookie = hdrs?.entries?.firstOrNull { it.key.equals("Cookie", ignoreCase = true) }?.value
          val reqCookie = if (!cmCookie.isNullOrEmpty()) cmCookie else headerCookie
          val sniffHeaders = LinkedHashMap<String, String>()
          if (hdrs != null) {
            for ((k, v) in hdrs) {
              val kl = k.lowercase()
              if (v.isNotEmpty() && (kl == "referer" || kl == "origin" || kl == "user-agent" ||
                  kl == "accept" || kl == "cookie" || kl.startsWith("sec-fetch-"))) {
                sniffHeaders[k] = v
              }
            }
          }
          if (!reqCookie.isNullOrEmpty()) sniffHeaders["Cookie"] = reqCookie
          val getHdr = { name: String -> hdrs?.entries?.firstOrNull { it.key.equals(name, ignoreCase = true) }?.value }
          forwardMediaUrl(
            u,
            request.isForMainFrame,
            getHdr("Referer"),
            getHdr("Origin"),
            getHdr("User-Agent") ?: sniffHeaders["User-Agent"],
            reqCookie,
            getHdr("Accept"),
            sniffHeaders
          )
        }
      }
      return orig.shouldInterceptRequest(view, request)
    }

    private fun handleOverrideUrl(view: WebView?, u: String?, isRedirect: Boolean): Boolean {
      if (u.isNullOrBlank()) return false
      val low = u.trim().lowercase()
      if (low.startsWith("magnet:") || low.endsWith(".torrent") || low.contains(".torrent?") || low.contains(".torrent#")) {
        // Route to ADM's pre-filled AddDownloadModal; never auto-add the torrent.
        this@MainActivity.openTorrentInAdm(u.trim())
        return true
      }
      // 2) Main-frame ad/tracker navigations, popunder patterns and redirects are
      //    blocked when shields are active for this site (per-site allowlist respected).
      if (low.startsWith("http://") || low.startsWith("https://")) {
        if (isShieldsActiveForCurrentSite() && (isBlockedAdHost(u.trim()) || isPopunderUrl(low))) {
          reportShieldBlocked()
          Log.i(tag, "[shield] blocked ad redirect (${shortUrl(u.trim())}) isRedirect=$isRedirect")
          return true
        }
        return false
      }
      // 3) Unsolicited app-scheme redirects launched by ad scripts (intent://, market://,
      //    custom app links). Normal browsing schemes pass through to Wry untouched.
      if (currentPageIsLocalUi || !isShieldsActiveForCurrentSite()) return false
      val scheme = low.substringBefore(':', "")
      if (scheme.isEmpty() || scheme in ALLOWED_URL_SCHEMES) return false
      reportShieldBlocked()
      Log.i(tag, "[shield] blocked scheme redirect scheme=$scheme (${shortUrl(u.trim())}) isRedirect=$isRedirect")
      return true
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
      applyIncognitoMode(view)
      val local = isLocalUiUrl(url)
      updatePageTrust(url)
      if (!url.isNullOrBlank()) {
        if (local) {
          if (url.startsWith("http://tauri.localhost") || url.startsWith("http://127.0.0.1") || url.startsWith("http://localhost")) {
            lastLocalUiUrl = url
          }
        } else {
          currentUrl = url
          currentTitle = ""
          try {
            currentPageHost = URL(url).host.lowercase()
          } catch (_: Exception) {
          }
          syncActiveTab(url, hostOf(url))
        }
      }
      try {
        view?.settings?.apply {
          setSupportZoom(!local)
          builtInZoomControls = !local
          displayZoomControls = false
        }
      } catch (_: Exception) {
      }
      mainHandler.post {
        isLoading = true
        reloadButton?.text = "✕"
        progressStrip?.visibility = View.VISIBLE
        if (!local && !url.isNullOrBlank()) updateUrlField(url)
        applyChromeVisibility()
        if (local) closeDrawer()
      }
      orig.onPageStarted(view, url, favicon)
    }

    override fun onPageFinished(view: WebView?, url: String?) {
      orig.onPageFinished(view, url)
      if (view != null) {
        activeWebView = view
        val finalUrl = (url ?: try { view.url } catch (_: Exception) { null } ?: currentUrl).orEmpty()
        val local = isLocalUiUrl(finalUrl)
        updatePageTrust(finalUrl)
        val title = try { view.title ?: "" } catch (_: Exception) { "" }
        if (!local && finalUrl.startsWith("http")) {
          currentUrl = finalUrl
          currentTitle = title
          try {
            currentPageHost = URL(finalUrl).host.lowercase()
          } catch (_: Exception) {
          }
          // Don't overwrite a real page title with a bare hostname; preserve the title as-is
          syncActiveTab(finalUrl, title)
          recordHistory(finalUrl, title)
        } else if (local && (finalUrl.startsWith("http://tauri.localhost") || finalUrl.startsWith("http://127.0.0.1") || finalUrl.startsWith("http://localhost"))) {
          lastLocalUiUrl = finalUrl
        }
        mainHandler.post {
          isLoading = false
          reloadButton?.text = "↻"
          progressStrip?.visibility = View.GONE
          if (!local) updateUrlField(finalUrl)
          applyChromeVisibility()
          if (local) {
            dispatchPendingReactAction()
            flushPendingLocalUiCallbacks()
          }
          if (drawerOpen) {
            drawerSubtitle?.text = if (currentPageHost.isNotEmpty()) currentPageHost else "Fast private browsing"
          }
        }
        refreshCapturedBadgeAsync()
        refreshBrowserStateAsync(false)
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
      if (!url.isNullOrBlank() && url.startsWith("http") && !isLocalUiUrl(url)) {
        currentUrl = url
        mainHandler.post {
          if (!currentPageIsLocalUi) updateUrlField(url)
        }
      }
    }
  }

  // Wraps Wry's RustWebChromeClient without replacing any of its behaviour: every
  // callback Wry implements is forwarded to the original client; only onCreateWindow is
  // added so popups/popunders are inspected instead of being silently dropped.
  private inner class AdmWebChromeClient(private val orig: WebChromeClient?) : WebChromeClient() {
    override fun onCreateWindow(view: WebView?, isDialog: Boolean, isUserGesture: Boolean, resultMsg: Message?): Boolean {
      val transport = resultMsg?.obj as? WebView.WebViewTransport ?: return false
      val host = view ?: return false
      val probe = try {
        WebView(this@MainActivity)
      } catch (_: Throwable) {
        return false
      }
      // Throwaway probe WebView: it only exists so the popup's target URL is delivered to
      // shouldOverrideUrlLoading. It is never attached, shown, or allowed to load content.
      try {
        probe.settings.javaScriptEnabled = false
        probe.settings.javaScriptCanOpenWindowsAutomatically = false
        probe.settings.setSupportMultipleWindows(false)
        probe.settings.blockNetworkImage = true
      } catch (_: Exception) {
      }
      val settled = AtomicBoolean(false)
      val settle: (String?) -> Unit = { target ->
        if (settled.compareAndSet(false, true)) {
          try {
            handlePopupTarget(host, target, isDialog, isUserGesture)
          } catch (t: Throwable) {
            Log.w(tag, "[shield] popup handling error: ${t.javaClass.simpleName}: ${t.message}")
          }
          mainHandler.postDelayed({
            try {
              probe.destroy()
            } catch (_: Exception) {
            }
          }, 900L)
        }
      }
      probe.webViewClient = object : WebViewClient() {
        override fun shouldOverrideUrlLoading(v: WebView?, request: WebResourceRequest?): Boolean {
          settle(request?.url?.toString())
          return true
        }

        @Suppress("DEPRECATION")
        override fun shouldOverrideUrlLoading(v: WebView?, url: String?): Boolean {
          settle(url)
          return true
        }
      }
      transport.webView = probe
      try {
        resultMsg.sendToTarget()
      } catch (t: Throwable) {
        Log.w(tag, "[shield] popup transport failed: ${t.message}")
        try {
          probe.destroy()
        } catch (_: Exception) {
        }
        return false
      }
      // Fallback for popups that never hit shouldOverrideUrlLoading (e.g. about:blank).
      mainHandler.postDelayed({
        if (!settled.get()) {
          val seen = try { probe.url ?: probe.originalUrl } catch (_: Exception) { null }
          settle(seen)
        }
      }, 350L)
      return true
    }

    // ---- Wry RustWebChromeClient callbacks forwarded verbatim ----
    override fun onShowCustomView(view: View?, callback: CustomViewCallback?) {
      if (orig != null) orig.onShowCustomView(view, callback) else super.onShowCustomView(view, callback)
    }

    override fun onHideCustomView() {
      if (orig != null) orig.onHideCustomView() else super.onHideCustomView()
    }

    override fun onPermissionRequest(request: PermissionRequest?) {
      if (request == null) return
      if (orig != null) orig.onPermissionRequest(request) else request.deny()
    }

    override fun onPermissionRequestCanceled(request: PermissionRequest?) {
      orig?.onPermissionRequestCanceled(request)
    }

    override fun getDefaultVideoPoster(): Bitmap? {
      return orig?.defaultVideoPoster ?: super.getDefaultVideoPoster()
    }

    override fun onJsAlert(view: WebView?, url: String?, message: String?, result: JsResult?): Boolean {
      return orig?.onJsAlert(view, url, message, result) ?: super.onJsAlert(view, url, message, result)
    }

    override fun onJsConfirm(view: WebView?, url: String?, message: String?, result: JsResult?): Boolean {
      return orig?.onJsConfirm(view, url, message, result) ?: super.onJsConfirm(view, url, message, result)
    }

    override fun onJsPrompt(view: WebView?, url: String?, message: String?, defaultValue: String?, result: JsPromptResult?): Boolean {
      return orig?.onJsPrompt(view, url, message, defaultValue, result) ?: super.onJsPrompt(view, url, message, defaultValue, result)
    }

    override fun onJsBeforeUnload(view: WebView?, url: String?, message: String?, result: JsResult?): Boolean {
      return orig?.onJsBeforeUnload(view, url, message, result) ?: super.onJsBeforeUnload(view, url, message, result)
    }

    override fun onGeolocationPermissionsShowPrompt(origin: String?, callback: GeolocationPermissions.Callback?) {
      if (orig != null) orig.onGeolocationPermissionsShowPrompt(origin, callback) else super.onGeolocationPermissionsShowPrompt(origin, callback)
    }

    override fun onGeolocationPermissionsHidePrompt() {
      if (orig != null) orig.onGeolocationPermissionsHidePrompt() else super.onGeolocationPermissionsHidePrompt()
    }

    override fun onShowFileChooser(
      webView: WebView?,
      filePathCallback: ValueCallback<Array<Uri?>?>?,
      fileChooserParams: FileChooserParams?
    ): Boolean {
      if (orig != null) return orig.onShowFileChooser(webView, filePathCallback, fileChooserParams)
      return super.onShowFileChooser(webView, filePathCallback, fileChooserParams)
    }

    override fun onConsoleMessage(consoleMessage: ConsoleMessage?): Boolean {
      if (orig != null && consoleMessage != null) return orig.onConsoleMessage(consoleMessage)
      return super.onConsoleMessage(consoleMessage)
    }

    override fun onReceivedTitle(view: WebView?, title: String?) {
      if (orig != null) orig.onReceivedTitle(view, title) else super.onReceivedTitle(view, title)
      if (!currentPageIsLocalUi && !title.isNullOrBlank()) {
        currentTitle = title
        // Send page title to React land so "Use webpage title as file name" uses the real tab title
        mainHandler.post {
          try {
            val wv = activeWebView ?: findWebView(window.decorView)
            if (wv == null) {
              // Window is not available, skip sending title
            } else {
              val js = "(function(){try{if(window.__admSetPageTitle){window.__admSetPageTitle('$title');}}catch(e){}})()"
              wv.evaluateJavascript(js, null)
            }
          } catch (_: Exception) {}
          if (drawerOpen) drawerSubtitle?.text = if (currentPageHost.isNotEmpty()) currentPageHost else "Fast private browsing"
        }
      }
    }

    override fun onProgressChanged(view: WebView?, newProgress: Int) {
      if (orig != null) orig.onProgressChanged(view, newProgress) else super.onProgressChanged(view, newProgress)
    }

    override fun onReceivedIcon(view: WebView?, icon: Bitmap?) {
      if (orig != null) orig.onReceivedIcon(view, icon) else super.onReceivedIcon(view, icon)
    }

    override fun onExceededDatabaseQuota(
      url: String?,
      databaseIdentifier: String?,
      quota: Long,
      estimatedDatabaseSize: Long,
      currentDatabaseSize: Long,
      quotaUpdater: android.webkit.WebStorage.QuotaUpdater?
    ) {
      if (orig != null) {
        orig.onExceededDatabaseQuota(url, databaseIdentifier, quota, estimatedDatabaseSize, currentDatabaseSize, quotaUpdater)
      } else {
        super.onExceededDatabaseQuota(url, databaseIdentifier, quota, estimatedDatabaseSize, currentDatabaseSize, quotaUpdater)
      }
    }

    override fun onRequestFocus(view: WebView?) {
      if (orig != null) orig.onRequestFocus(view) else super.onRequestFocus(view)
    }

    override fun onCloseWindow(window: WebView?) {
      if (orig != null) orig.onCloseWindow(window) else super.onCloseWindow(window)
    }
  }

  private fun ensureWebChromeWrapper(wv: WebView) {
    try {
      val current = wv.webChromeClient
      if (current is AdmWebChromeClient) return
      if (current == null) return
      wv.webChromeClient = AdmWebChromeClient(current)
      Log.i(tag, "[shield] webChromeClient wrapped (${current.javaClass.simpleName})")
    } catch (t: Throwable) {
      Log.w(tag, "[shield] webChromeClient wrap failed: ${t.javaClass.simpleName}: ${t.message}")
    }
  }

  private fun handlePopupTarget(origin: WebView?, rawUrl: String?, isDialog: Boolean, isUserGesture: Boolean) {
    val raw = rawUrl?.trim().orEmpty()
    val low = raw.lowercase()
    // Legitimate magnet / .torrent popups open the pre-filled AddDownloadModal
    // in ADM instead of being dropped or auto-added.
    if (low.startsWith("magnet:") || low.endsWith(".torrent") || low.contains(".torrent?") || low.contains(".torrent#")) {
      openTorrentInAdm(raw)
      Log.i(tag, "[shield] popup torrent opened in ADM add modal")
      return
    }
    if (!isShieldsActiveForCurrentSite()) {
      // Shields off or site allowlisted: route real popups into the main WebView.
      routePopupToMain(origin, raw)
      return
    }
    if (raw.isEmpty() || low == "about:blank" || low.startsWith("javascript:")) {
      reportShieldBlocked()
      Log.i(tag, "[shield] blocked blank popup (gesture=$isUserGesture dialog=$isDialog)")
      return
    }
    if (low.startsWith("http://") || low.startsWith("https://")) {
      if (isBlockedAdHost(raw)) {
        reportShieldBlocked()
        Log.i(tag, "[shield] blocked popup (${shortUrl(raw)}) gesture=$isUserGesture")
        return
      }
      routePopupToMain(origin, raw)
      return
    }
    val scheme = low.substringBefore(':', "")
    if (scheme in ALLOWED_URL_SCHEMES && scheme != "about" && scheme != "data" && scheme != "blob" && scheme != "javascript") {
      routePopupToMain(origin, raw)
      return
    }
    reportShieldBlocked()
    Log.i(tag, "[shield] blocked popup scheme=${if (scheme.isEmpty()) "?" else scheme} (${shortUrl(raw)})")
  }

  private fun routePopupToMain(origin: WebView?, rawUrl: String) {
    val low = rawUrl.lowercase()
    if (rawUrl.isEmpty() || low == "about:blank") return
    if (!(low.startsWith("http://") || low.startsWith("https://"))) return
    val target = activeWebView ?: findWebView(window.decorView) ?: origin
    if (target == null) {
      toast("Cannot open popup link")
      return
    }
    Log.i(tag, "[shield] popup routed to main WebView (${shortUrl(rawUrl)})")
    try {
      target.loadUrl(rawUrl)
    } catch (_: Exception) {
    }
  }

  private fun setAutofillEnabled(wv: WebView) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      try {
        wv.importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_YES
      } catch (_: Throwable) {
      }
    }
  }

  private fun installCaptureWebViewClient() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
    captureExecutor.execute { loadBridgeInfo(true) }
    val wv = findWebView(window.decorView) ?: return
    activeWebView = wv
    setAutofillEnabled(wv)
    attachNativeChrome(wv)
    // Real popup control: every popup comes through onCreateWindow (safe wrapper that
    // delegates to Wry's RustWebChromeClient), while script-initiated window.open calls
    // without a user gesture are rejected by the WebView engine itself.
    try {
      wv.settings.javaScriptCanOpenWindowsAutomatically = false
      wv.settings.setSupportMultipleWindows(true)
    } catch (_: Throwable) {
    }
    ensureWebChromeWrapper(wv)
    val orig = wv.webViewClient
    if (orig is AdmCaptureWebViewClient) return
    try {
      wv.addJavascriptInterface(AdmJsBridge(), "AdmBridge")
    } catch (_: Throwable) {
    }
    wv.webViewClient = AdmCaptureWebViewClient(orig)
    Log.i(tag, "[capture] shouldInterceptRequest + AdmBridge attached to WebView (${wv.javaClass.simpleName})")
    refreshBrowserStateAsync(false)
    refreshCapturedBadgeAsync()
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
    if (low.startsWith("magnet:") || low.startsWith("http://") || low.startsWith("https://")) {
      // External magnet / .torrent link: open the pre-filled AddDownloadModal
      // so the user chooses name, location and Add or Start. Never auto-download.
      openTorrentInAdm(data)
      return
    }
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
        mainHandler.post { openTorrentInAdm(resolved) }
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
