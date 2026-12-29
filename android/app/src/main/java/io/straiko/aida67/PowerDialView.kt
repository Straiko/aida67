package io.straiko.aida67

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.view.View
import kotlin.math.min

/**
 * Monochrome Comet-inspired orbital power button with inverted white active state.
 */
class PowerDialView(context: Context) : View(context) {

    var connected: Boolean = false
        set(value) {
            if (field != value) {
                field = value
                contentDescription = if (value) "Отключить VPN" else "Подключить VPN"
                invalidate()
            }
        }

    var busy: Boolean = false
        set(value) {
            if (field != value) {
                field = value
                invalidate()
            }
        }

    private val bgPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
    }
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textAlign = Paint.Align.CENTER
        typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
    }
    private val orbitRect = RectF()
    private val arcBounds = RectF()

    init {
        isClickable = true
        isFocusable = true
        contentDescription = "Подключить VPN"
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val w = (300 * resources.displayMetrics.density).toInt()
        val h = (210 * resources.displayMetrics.density).toInt()
        setMeasuredDimension(resolveSize(w, widthMeasureSpec), resolveSize(h, heightMeasureSpec))
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val cx = width / 2f
        val cy = height / 2f
        val d = resources.displayMetrics.density
        val r = min(width * 0.28f, height * 0.36f)

        // Subtle Comet orbital ellipses
        canvas.save()
        canvas.rotate(-13f, cx, cy)
        orbitRect.set(cx - r * 1.95f, cy - r * 0.56f, cx + r * 1.95f, cy + r * 0.56f)
        strokePaint.color = Color.argb(30, 250, 250, 250)
        strokePaint.strokeWidth = 1.0f * d
        canvas.drawOval(orbitRect, strokePaint)
        canvas.restore()

        canvas.save()
        canvas.rotate(18f, cx, cy)
        orbitRect.set(cx - r * 1.55f, cy - r * 0.85f, cx + r * 1.55f, cy + r * 0.85f)
        strokePaint.color = Color.argb(18, 250, 250, 250)
        strokePaint.strokeWidth = 1.0f * d
        canvas.drawOval(orbitRect, strokePaint)
        canvas.restore()

        // Main circular button
        if (connected) {
            strokePaint.color = Color.argb(100, 250, 250, 250)
            strokePaint.strokeWidth = 1.0f * d
            canvas.drawCircle(cx, cy, r + 9f * d, strokePaint)
            bgPaint.color = Color.parseColor("#FAFAFA")
            canvas.drawCircle(cx, cy, r, bgPaint)
        } else {
            bgPaint.color = Color.parseColor("#141417")
            canvas.drawCircle(cx, cy, r, bgPaint)
            strokePaint.color = if (busy) Color.parseColor("#FAFAFA") else Color.parseColor("#3A3A42")
            strokePaint.strokeWidth = 1.4f * d
            canvas.drawCircle(cx, cy, r, strokePaint)
        }

        val fg = if (connected) Color.parseColor("#09090B") else Color.parseColor("#FAFAFA")
        val gR = r * 0.23f
        val gCy = cy - r * 0.12f
        arcBounds.set(cx - gR, gCy - gR, cx + gR, gCy + gR)
        strokePaint.color = fg
        strokePaint.strokeWidth = 2.6f * d
        canvas.drawArc(arcBounds, -50f, 280f, false, strokePaint)
        canvas.drawLine(cx, gCy - gR * 1.25f, cx, gCy - gR * 0.15f, strokePaint)

        textPaint.color = fg
        textPaint.textSize = 12f * d
        val label = when {
            busy -> "Подключение…"
            connected -> "Отключить"
            else -> "Подключить"
        }
        canvas.drawText(label, cx, cy + r * 0.38f, textPaint)
    }
}
