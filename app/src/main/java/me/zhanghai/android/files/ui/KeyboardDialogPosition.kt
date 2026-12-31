/*
 * Copyright (c) 2026 OpenManager
 * All Rights Reserved.
 */

package me.zhanghai.android.files.ui

import android.app.Activity
import android.app.Dialog
import android.graphics.Rect
import android.os.Build
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import androidx.appcompat.app.AlertDialog
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import me.zhanghai.android.files.util.dpToDimensionPixelSize

/**
 * Keeps a dialog with a text field right above the keyboard while there is one, so that as much of
 * it as possible is seen (TG #1302), and in the middle of the screen, as any other dialog, when
 * there is none.
 *
 * Only the keyboard decides, never where the dialog is, so moving it cannot move it again.
 */
class KeyboardDialogPosition private constructor(
    private val dialog: Dialog,
    activity: Activity
) {
    private val decorView: View = dialog.window!!.decorView
    private val activityDecorView: View = activity.window.decorView
    private val minKeyboardHeight = activity.dpToDimensionPixelSize(MIN_KEYBOARD_HEIGHT_DP)

    private val updateRunnable = Runnable { update() }

    /** Whether the dialog was put above the keyboard the last time that something changed. */
    var isAboveKeyboard = false
        private set

    private fun update() {
        isAboveKeyboard = isKeyboardShown()
        val gravity = if (isAboveKeyboard) {
            Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL
        } else {
            Gravity.CENTER
        }
        val window = dialog.window ?: return
        if (window.attributes.gravity != gravity) {
            window.setGravity(gravity)
        }
    }

    /**
     * A floating keyboard, or only the bar that goes with a hardware one, leaves the screen free:
     * the dialog would be at the bottom of it for nothing.
     */
    private fun isKeyboardShown(): Boolean {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val ime = WindowInsetsCompat.Type.ime()
            if (ViewCompat.getRootWindowInsets(decorView)?.isVisible(ime) != true) {
                return false
            }
            // The dialog is laid out above the keyboard, so its own inset is always 0: the window
            // behind it knows the height.
            val behind = ViewCompat.getRootWindowInsets(activityDecorView)
            return behind == null || !behind.isVisible(ime) ||
                behind.getInsets(ime).bottom >= minKeyboardHeight
        }
        // These versions have no inset for the keyboard, and the one that WindowInsetsCompat works
        // out is 0 as well in a window that does not reach the bottom of the screen. What they do
        // tell is the area where a window that is resized for the keyboard can be.
        val visibleFrame = Rect().also { decorView.getWindowVisibleDisplayFrame(it) }
        val location = IntArray(2).also { activityDecorView.getLocationOnScreen(it) }
        val bottom = location[1] + activityDecorView.height
        return bottom - visibleFrame.bottom >= minKeyboardHeight
    }

    private fun start(showKeyboard: Boolean) {
        val window = dialog.window!!
        val state = if (showKeyboard) {
            WindowManager.LayoutParams.SOFT_INPUT_STATE_VISIBLE
        } else {
            window.attributes.softInputMode and WindowManager.LayoutParams.SOFT_INPUT_MASK_STATE
        }
        window.setSoftInputMode(state or WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
        ViewCompat.setOnApplyWindowInsetsListener(decorView) { view, insets ->
            update()
            // The window behind may hear of the keyboard a little later.
            view.removeCallbacks(updateRunnable)
            view.postDelayed(updateRunnable, UPDATE_AGAIN_DELAY_MILLIS)
            ViewCompat.onApplyWindowInsets(view, insets)
        }
        // Before Android 11 the keyboard only moves or resizes the window.
        decorView.viewTreeObserver.addOnGlobalLayoutListener { update() }
    }

    companion object {
        /** More than a navigation bar and the bar of a keyboard, less than any keyboard. */
        private const val MIN_KEYBOARD_HEIGHT_DP = 100
        private const val UPDATE_AGAIN_DELAY_MILLIS = 300L
        private const val VERTICAL_INSET_DP = 8

        /** Takes away the 80dp of margin that would be left between the dialog and the keyboard. */
        fun prepare(builder: MaterialAlertDialogBuilder) {
            val inset = builder.context.dpToDimensionPixelSize(VERTICAL_INSET_DP)
            builder.setBackgroundInsetTop(inset).setBackgroundInsetBottom(inset)
        }

        /**
         * For a dialog that was created but not shown yet.
         *
         * @param showKeyboard whether the keyboard comes up with the dialog
         */
        fun attach(
            dialog: Dialog,
            activity: Activity,
            showKeyboard: Boolean = false
        ): KeyboardDialogPosition =
            KeyboardDialogPosition(dialog, activity).apply { start(showKeyboard) }
    }
}

/** [MaterialAlertDialogBuilder.create] for a dialog with a text field: see [KeyboardDialogPosition]. */
fun MaterialAlertDialogBuilder.createAboveKeyboard(
    activity: Activity,
    showKeyboard: Boolean = false
): AlertDialog {
    KeyboardDialogPosition.prepare(this)
    return create().also { KeyboardDialogPosition.attach(it, activity, showKeyboard) }
}
