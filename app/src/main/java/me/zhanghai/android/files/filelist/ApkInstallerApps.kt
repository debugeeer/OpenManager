/*
 * Copyright (c) 2026 OpenManager
 * All Rights Reserved.
 */

package me.zhanghai.android.files.filelist

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Handler
import android.os.Looper
import me.zhanghai.android.files.R
import me.zhanghai.android.files.file.MimeType
import me.zhanghai.android.files.settings.Settings
import me.zhanghai.android.files.util.createInstallPackageIntent
import me.zhanghai.android.files.util.showToast
import me.zhanghai.android.files.util.valueCompat

/** The app chosen in Settings to install APKs instead of Shizuku, root or the system (#49). */
object ApkInstallerApps {
    class App(val packageName: String, val activityName: String, val label: String)

    fun isChosen(): Boolean = chosenPackage().isNotEmpty()

    private fun chosenPackage(): String = Settings.APK_INSTALLER_APP.valueCompat.trim()

    /** The other apps that say that they install an APK, each of them once. */
    fun find(context: Context): List<App> {
        val uri = Uri.parse("content://${context.packageName}/app.apk")
        val packageManager = context.packageManager
        @Suppress("DEPRECATION")
        return listOf(Intent.ACTION_INSTALL_PACKAGE, Intent.ACTION_VIEW)
            .flatMap { action ->
                packageManager.queryIntentActivities(
                    Intent(action).setDataAndType(uri, MimeType.APK.value),
                    PackageManager.MATCH_DEFAULT_ONLY
                )
            }
            .filter { it.activityInfo.exported && it.activityInfo.packageName != context.packageName }
            .distinctBy { it.activityInfo.packageName }
            .map {
                App(
                    it.activityInfo.packageName, it.activityInfo.name,
                    it.loadLabel(packageManager).toString()
                )
            }
            .sortedBy { it.label.lowercase() }
    }

    /** For the chosen app, or for the system if none is chosen or it was uninstalled. */
    fun createIntent(context: Context, uri: Uri): Intent {
        val intent = uri.createInstallPackageIntent()
        if (!isChosen()) {
            return intent
        }
        val packageName = chosenPackage()
        val app = find(context).firstOrNull { it.packageName == packageName }
        if (app == null) {
            Handler(Looper.getMainLooper()).post {
                context.showToast(context.getString(R.string.om_apk_installer_app_missing_format, packageName))
            }
            return intent
        }
        return intent.setAction(Intent.ACTION_VIEW).setClassName(app.packageName, app.activityName)
    }
}
