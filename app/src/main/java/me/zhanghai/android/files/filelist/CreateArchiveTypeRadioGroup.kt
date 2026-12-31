/*
 * Copyright (c) 2019 Hai Zhang <dreaming.in.code.zh@gmail.com>
 * All Rights Reserved.
 */

package me.zhanghai.android.files.filelist

import android.content.Context
import android.os.Bundle
import android.util.AttributeSet
import android.view.View
import android.widget.RadioButton
import android.widget.RadioGroup
import androidx.core.view.AccessibilityDelegateCompat
import androidx.core.view.ViewCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat.AccessibilityActionCompat
import androidx.core.view.children
import androidx.core.view.isGone
import androidx.core.view.isVisible
import me.zhanghai.android.files.R
import me.zhanghai.android.files.settings.Settings
import me.zhanghai.android.files.util.valueCompat

/**
 * Arranges archive format radio buttons in a grid, while keeping them as direct [RadioGroup]
 * children so mutual exclusion works natively. Only one row is shown: the usual formats, or the
 * chosen one in place of the last of them, and an arrow that shows the rest below.
 */
class CreateArchiveTypeRadioGroup : RadioGroup {
    private var onCheckedChangeListener: OnCheckedChangeListener? = null

    /** The formats that can be chosen now, in the order of the layout. */
    private val offeredIds = linkedSetOf<Int>()

    /** The formats next to the arrow. */
    private var rowIds = emptyList<Int>()

    private lateinit var moreButton: View

    var isExpanded = false
        set(value) {
            if (field == value) return
            field = value
            updateChildren()
        }

    constructor(context: Context) : super(context)

    constructor(context: Context, attrs: AttributeSet?) : super(context, attrs)

    init {
        check(Settings.CREATE_ARCHIVE_TYPE.valueCompat)
        super.setOnCheckedChangeListener { group, checkedId ->
            // MDict and the formats of a single file are chosen for that file: the next archive is a
            // normal one again.
            if (checkedId !in ONE_TIME_IDS) {
                Settings.CREATE_ARCHIVE_TYPE.putValue(checkedId)
            }
            updateChildren()
            onCheckedChangeListener?.onCheckedChanged(group, checkedId)
        }
    }

    override fun onFinishInflate() {
        for (child in children) {
            if (child !is RadioButton) continue
            child.buttonDrawable = null
            if (!child.isGone) offeredIds += child.id
            // A tap on the one that was already chosen is a choice too.
            child.setOnClickListener { isExpanded = false }
        }
        moreButton = findViewById(R.id.moreTypesButton)
        moreButton.setOnClickListener { isExpanded = !isExpanded }
        ViewCompat.setAccessibilityDelegate(moreButton, object : AccessibilityDelegateCompat() {
            override fun onInitializeAccessibilityNodeInfo(
                host: View,
                info: AccessibilityNodeInfoCompat
            ) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                // TalkBack says "collapsed" or "expanded" because of these.
                info.addAction(
                    if (isExpanded) {
                        AccessibilityActionCompat.ACTION_COLLAPSE
                    } else {
                        AccessibilityActionCompat.ACTION_EXPAND
                    }
                )
            }

            override fun performAccessibilityAction(host: View, action: Int, args: Bundle?): Boolean =
                when (action) {
                    AccessibilityNodeInfoCompat.ACTION_EXPAND -> {
                        isExpanded = true
                        true
                    }
                    AccessibilityNodeInfoCompat.ACTION_COLLAPSE -> {
                        isExpanded = false
                        true
                    }
                    else -> super.performAccessibilityAction(host, action, args)
                }
        })
        super.onFinishInflate()
        updateChildren()
    }

    override fun setOnCheckedChangeListener(listener: OnCheckedChangeListener?) {
        onCheckedChangeListener = listener
    }

    /** Whether the format can be chosen, be it in the row or below: its visibility says only that. */
    fun setOffered(id: Int, offered: Boolean) {
        // In the order of the layout, whatever was offered first.
        val ids = children.filterIsInstance<RadioButton>().map { it.id }
            .filter { if (it == id) offered else it in offeredIds }.toList()
        offeredIds.clear()
        offeredIds += ids
        updateChildren()
    }

    private fun updateChildren() {
        // The radio buttons change while they are added too.
        if (!::moreButton.isInitialized) return
        rowIds = ArchiveTypeRow.of(offeredIds.toList(), PREFERRED_IDS, checkedRadioButtonId)
        for (child in children) {
            if (child is RadioButton) {
                child.isVisible = child.id in offeredIds && (isExpanded || child.id in rowIds)
            }
        }
        moreButton.rotation = if (isExpanded) 180f else 0f
        moreButton.contentDescription = context.getString(
            if (isExpanded) R.string.om_archive_types_fewer else R.string.om_archive_types_more
        )
        requestLayout()
    }

    /** The row with its arrow, which does not move when the rest is shown, and the rest. */
    private fun cells(): List<View> {
        val row = rowIds.map { findViewById<View>(it) }
        return row + moreButton + children.filter { it.isVisible && it !== moreButton && it !in row }
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val cells = cells()
        val columns = ArchiveTypeRow.COLUMNS
        val widthMode = MeasureSpec.getMode(widthMeasureSpec)
        val widthSize = MeasureSpec.getSize(widthMeasureSpec)
        val availableWidth = if (widthMode == MeasureSpec.UNSPECIFIED) {
            0
        } else {
            (widthSize - paddingLeft - paddingRight).coerceAtLeast(0)
        }
        val cellWidth = if (availableWidth > 0) availableWidth / columns else 0
        val childWidthSpec = if (cellWidth > 0) {
            MeasureSpec.makeMeasureSpec(cellWidth, MeasureSpec.EXACTLY)
        } else {
            MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)
        }
        val childHeightSpec = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)

        var totalHeight = paddingTop + paddingBottom
        var maxRowWidth = 0
        for (row in cells.chunked(columns)) {
            for (child in row) {
                child.measure(childWidthSpec, childHeightSpec)
            }
            totalHeight += row.maxOf { it.measuredHeight }
            maxRowWidth = maxOf(maxRowWidth, row.sumOf { it.measuredWidth })
        }
        val measuredWidth = if (widthMode == MeasureSpec.EXACTLY) {
            widthSize
        } else {
            resolveSize(maxRowWidth + paddingLeft + paddingRight, widthMeasureSpec)
        }
        setMeasuredDimension(measuredWidth, resolveSize(totalHeight, heightMeasureSpec))
    }

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        val columns = ArchiveTypeRow.COLUMNS
        val isRtl = layoutDirection == View.LAYOUT_DIRECTION_RTL
        val cellWidth = (r - l - paddingLeft - paddingRight).coerceAtLeast(0) / columns
        var top = paddingTop
        for (row in cells().chunked(columns)) {
            val rowHeight = row.maxOf { it.measuredHeight }
            for ((col, child) in row.withIndex()) {
                val visualCol = if (isRtl) columns - 1 - col else col
                val childLeft = paddingLeft + visualCol * cellWidth
                val childTop = top + (rowHeight - child.measuredHeight) / 2
                child.layout(
                    childLeft,
                    childTop,
                    childLeft + cellWidth,
                    childTop + child.measuredHeight
                )
            }
            top += rowHeight
        }
    }

    companion object {
        private val PREFERRED_IDS = listOf(R.id.zipRadio, R.id.sevenZRadio, R.id.tarGzRadio)

        private val ONE_TIME_IDS = setOf(
            R.id.mdictRadio, R.id.gzRadio, R.id.xzRadio, R.id.zstRadio, R.id.bz2Radio, R.id.lz4Radio
        )
    }
}
