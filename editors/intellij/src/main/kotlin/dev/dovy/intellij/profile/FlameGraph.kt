// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij.profile

import com.intellij.ui.JBColor
import com.intellij.util.ui.GraphicsUtil
import com.intellij.util.ui.JBUI
import com.intellij.util.ui.UIUtil
import java.awt.Color
import java.awt.Cursor
import java.awt.Dimension
import java.awt.Graphics
import java.awt.Graphics2D
import java.awt.Point
import java.awt.Rectangle
import java.awt.event.KeyAdapter
import java.awt.event.KeyEvent
import java.awt.event.MouseAdapter
import java.awt.event.MouseEvent
import javax.swing.JComponent
import javax.swing.Scrollable
import javax.swing.SwingUtilities

/** The colour of a frame: whose code it is. */
object FlameColors {
    val PROJECT = JBColor(Color(0xF47230), Color(0xE76624))
    val LIBRARY = JBColor(Color(0x6AABF1), Color(0x519CED))
    val NATIVE = JBColor(Color(0xC8C8C4), Color(0x8C8C88))

    /** The text on a frame, the same on all of them in both themes. */
    val INK = Color(0x191919)

    fun of(origin: Origin): JBColor = when (origin) {
        Origin.PROJECT -> PROJECT
        Origin.LIBRARY -> LIBRARY
        Origin.NATIVE -> NATIVE
    }
}

/**
 * A flame graph, the outermost function at the top: a frame is as wide as
 * what it took with all it called. A click opens a frame to the whole width,
 * a click on one above it closes it again, a double click opens the source.
 */
class FlameGraph(private val open: (Placed) -> Unit) : JComponent(), Scrollable {
    private class Box(val node: CallNode, val bounds: Rectangle)

    private var graph: Graph? = null
    private var root: CallNode? = null
    private var top: CallNode? = null
    private var boxes: List<Box> = emptyList()
    private var laidOutFor = -1

    /** Functions whose names hold this keep their colour, the others fade. */
    var find: String = ""
        set(value) {
            field = value.trim()
            repaint()
        }

    /** Told which frame is open. */
    var onOpen: (CallNode) -> Unit = {}

    /** Told which frame was clicked. */
    var onPick: (CallNode) -> Unit = {}

    init {
        font = JBUI.Fonts.smallFont()
        isFocusable = true
        toolTipText = ""
        val mouse = object : MouseAdapter() {
            override fun mouseClicked(e: MouseEvent) {
                if (!SwingUtilities.isLeftMouseButton(e)) return
                requestFocusInWindow()
                val node = at(e.point) ?: return
                if (e.clickCount == 2) {
                    open(node)
                } else {
                    zoom(node)
                    onPick(node)
                }
            }

            override fun mouseMoved(e: MouseEvent) {
                cursor = Cursor.getPredefinedCursor(if (at(e.point) != null) Cursor.HAND_CURSOR else Cursor.DEFAULT_CURSOR)
            }
        }
        addMouseListener(mouse)
        addMouseMotionListener(mouse)
        addKeyListener(object : KeyAdapter() {
            override fun keyPressed(e: KeyEvent) {
                if (e.keyCode == KeyEvent.VK_ESCAPE) root?.let { zoom(it) }
            }
        })
    }

    fun show(graph: Graph, root: CallNode) {
        this.graph = graph
        this.root = root
        zoom(root)
    }

    fun zoom(node: CallNode) {
        top = node
        laidOutFor = -1
        revalidate()
        repaint()
        onOpen(node)
    }

    private val row: Int get() = getFontMetrics(font).height + JBUI.scale(4)

    /** Frames of less than half a pixel are left out: nothing of them would show. */
    private fun layOut(width: Int) {
        if (width == laidOutFor) return
        laidOutFor = width
        val list = mutableListOf<Box>()
        val first = top
        if (first != null) {
            val above = generateSequence(first.parent) { it.parent }.toList().asReversed()
            above.forEachIndexed { i, n -> list += Box(n, Rectangle(0, i * row, width, row)) }
            fun lay(n: CallNode, x: Double, w: Double, depth: Int) {
                list += Box(n, Rectangle(x.toInt(), depth * row, maxOf(1, (x + w).toInt() - x.toInt()), row))
                var left = x
                for (c in n.children) {
                    val part = if (n.total > 0) w * c.total / n.total else 0.0
                    if (part >= 0.5) lay(c, left, part, depth + 1)
                    left += part
                }
            }
            lay(first, 0.0, width.toDouble(), above.size)
        }
        boxes = list
    }

    override fun getPreferredSize(): Dimension {
        layOut(maxOf(width, parent?.width ?: 0, 1))
        return Dimension(JBUI.scale(300), (boxes.maxOfOrNull { it.bounds.y + row } ?: 0))
    }

    private fun at(p: Point): CallNode? = boxes.firstOrNull { it.bounds.contains(p) }?.node

    override fun getToolTipText(event: MouseEvent): String? {
        val n = at(event.point) ?: return null
        val g = graph ?: return null
        val text = com.intellij.openapi.util.text.StringUtil.escapeXmlEntities(n.name)
        val place = if (n.place.isEmpty()) n.origin.title else com.intellij.openapi.util.text.StringUtil.escapeXmlEntities(n.place)
        return "<html><b>$text</b><br>${g.show(n.total)} (${percent(g.share(n.total))}), itself ${g.show(n.own)}<br>$place</html>"
    }

    override fun paintComponent(g: Graphics) {
        layOut(width)
        val g2 = g.create() as Graphics2D
        try {
            GraphicsUtil.setupAAPainting(g2)
            g2.font = font
            g2.color = UIUtil.getPanelBackground()
            g2.fillRect(0, 0, width, height)
            val metrics = g2.fontMetrics
            val gap = JBUI.scale(1)
            val pad = JBUI.scale(4)
            for (b in boxes) {
                if (!g2.clip.intersects(b.bounds)) continue
                val r = b.bounds
                val faded = find.isNotEmpty() && !b.node.name.contains(find, ignoreCase = true)
                val fill = if (b.node.parent == null) FlameColors.NATIVE else FlameColors.of(b.node.origin)
                g2.color = if (faded) com.intellij.ui.ColorUtil.mix(UIUtil.getPanelBackground(), fill, 0.3) else fill
                g2.fillRect(r.x, r.y, if (r.width > 3) r.width - gap else r.width, r.height - gap)
                val room = r.width - 2 * pad
                if (room > JBUI.scale(16)) {
                    g2.color = if (faded) UIUtil.getContextHelpForeground() else FlameColors.INK
                    g2.drawString(cut(b.node.name, room) { metrics.stringWidth(it) }, r.x + pad, r.y + metrics.ascent + JBUI.scale(1))
                }
            }
        } finally {
            g2.dispose()
        }
    }

    override fun getPreferredScrollableViewportSize(): Dimension = Dimension(JBUI.scale(600), JBUI.scale(260))
    override fun getScrollableUnitIncrement(r: Rectangle, orientation: Int, direction: Int): Int = row
    override fun getScrollableBlockIncrement(r: Rectangle, orientation: Int, direction: Int): Int = r.height
    override fun getScrollableTracksViewportWidth(): Boolean = true
    override fun getScrollableTracksViewportHeight(): Boolean = (parent?.height ?: 0) > preferredSize.height

    companion object {
        fun percent(v: Double): String = String.format(java.util.Locale.ROOT, "%.1f%%", v)

        /** [text] as far as it goes in [room], with an ellipsis when it is cut. */
        fun cut(text: String, room: Int, width: (String) -> Int): String {
            if (width(text) <= room) return text
            var (low, high) = 0 to text.length
            while (low < high) {
                val mid = (low + high + 1) / 2
                if (width(text.take(mid) + "…") <= room) low = mid else high = mid - 1
            }
            return if (low == 0) "" else text.take(low) + "…"
        }
    }
}
