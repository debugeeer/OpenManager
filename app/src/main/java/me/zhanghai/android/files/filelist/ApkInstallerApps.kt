/*
 * Copyright (c) 2026 OpenManager
 * All Rights Reserved.
 */

package me.zhanghai.android.files.filelist

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import me.zhanghai.android.files.R
import me.zhanghai.android.files.file.MimeType
import me.zhanghai.android.files.settings.Settings
import me.zhanghai.android.files.util.createInstallPackageIntent
import me.zhanghai.android.files.util.showToast
import me.zhanghai.android.files.util.valueCompat
import java.util.Locale

/**
 * What "Install APKs with" says in Settings: Shizuku, root or the system, another app, or Dhizuku
 * (#49).
 */
object ApkInstallerApps {
    class App(val packageName: String, val label: String)

    /** Saved in the place of a package name, which always has a dot. */
    const val DHIZUKU = "dhizuku"

    @Suppress("DEPRECATION")
    private val ACTIONS = listOf(Intent.ACTION_INSTALL_PACKAGE, Intent.ACTION_VIEW)

    fun isAppChosen(): Boolean = chosen().let { it.isNotEmpty() && it != DHIZUKU }

    fun isDhizukuChosen(): Boolean = chosen() == DHIZUKU

    private fun chosen(): String = Settings.APK_INSTALLER_APP.valueCompat.trim()

    /** The other apps that say that they install an APK, each of them once. */
    fun find(context: Context): List<App> {
        val packageManager = context.packageManager
        val uri = sampleUri(context, "app.apk")
        return ACTIONS
            .flatMap { action ->
                packageManager.queryIntentActivities(
                    Intent(action).setDataAndType(uri, MimeType.APK.value),
                    PackageManager.MATCH_DEFAULT_ONLY
                )
            }
            .filter { it.activityInfo.exported && it.activityInfo.packageName != context.packageName }
            .distinctBy { it.activityInfo.packageName }
            .map {
                // Not the name of the activity, which is often just "Install".
                App(
                    it.activityInfo.packageName,
                    it.activityInfo.applicationInfo.loadLabel(packageManager).toString()
                )
            }
            .sortedBy { it.label.lowercase() }
    }

    /** Whether the chosen app opens a file with this name; most of them only take plain APKs. */
    fun canInstall(context: Context, fileName: String): Boolean =
        isAppChosen() && findIntent(context, sampleUri(context, fileName), fileName) != null

    /** For the chosen app, or for the system if none is chosen or it was uninstalled. */
    fun createIntent(context: Context, uri: Uri, fileName: String): Intent {
        if (isAppChosen()) {
            findIntent(context, uri, fileName)?.let { return it }
            warnIfMissing(context)
        }
        return uri.createInstallPackageIntent()
    }

    fun warnIfMissing(context: Context) {
        if (!isAppChosen()) {
            return
        }
        val packageName = chosen()
        if (runCatching { context.packageManager.getPackageInfo(packageName, 0) }.isFailure) {
            context.showToast(context.getString(R.string.om_apk_installer_app_missing_format, packageName))
        }
    }

    /** With an action and a type that the app declares: since Android 13 it may get no others. */
    private fun findIntent(context: Context, uri: Uri, fileName: String): Intent? {
        val packageName = chosen()
        for (type in mimeTypes(fileName, packageName)) {
            for (action in ACTIONS) {
                val intent = Intent(action)
                    .setDataAndType(uri, type)
                    .setPackage(packageName)
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                val activity = context.packageManager
                    .queryIntentActivities(intent, PackageManager.MATCH_DEFAULT_ONLY)
                    .firstOrNull { it.activityInfo.exported }
                    ?.activityInfo
                    ?: continue
                return intent.setClassName(activity.packageName, activity.name)
            }
        }
        return null
    }

    /**
     * What to say that the file is, the best first. An APKS, XAPK or APKM is not an APK, and the
     * installer of the system would only say that it can't be parsed.
     */
    internal fun mimeTypes(fileName: String, packageName: String): List<String> {
        if (!ApkInstallHelper.isSplitApkBundleName(fileName)) {
            return listOf(MimeType.APK.value)
        }
        val ownType = when (fileName.substringAfterLast('.').lowercase(Locale.ROOT)) {
            "apkm" -> "application/vnd.apkm"
            "xapk" -> "application/xapk-package-archive"
            else -> "application/vnd.apks"
        }
        val types = listOf(ownType, "application/octet-stream", "application/zip")
        val isSystemInstaller = packageName.endsWith(".packageinstaller")
        return if (isSystemInstaller) types else types + MimeType.APK.value
    }

    private fun sampleUri(context: Context, fileName: String): Uri =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
            Uri.parse("content://${context.packageName}/${Uri.encode(fileName)}")
        } else {
            Uri.parse("file:///${Uri.encode(fileName)}")
        }
}
