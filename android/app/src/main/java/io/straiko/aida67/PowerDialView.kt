package io.straiko.aida67

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.view.View
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.min
import kotlin.math.sin

/**
 * Custom hardware-bezel power dial mirroring the AIDA67 Linux SensorPanel centerpiece.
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
    private val arcBounds = RectF()

    init {
        isClickable = true
        isFocusable = true
        contentDescription = "Подключить VPN"
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val desired = (204 * resources.displayMetrics.density).toInt()
        setMeasuredDimension(
            resolveSize(desired, widthMeasureSpec),
            resolveSize(desired, heightMeasureSpec)
        )
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val cx = width / 2f
        val cy = height / 2f
        val r = min(width, height) / 2f - 6f
        val density = resources.displayMetrics.density

        val accentColor = when {
            busy -> Color.parseColor("#F59E0B")
            connected -> Color.parseColor("#10B981")
            else -> Color.parseColor("#22D3EE")
        }

        // Outer metallic ring
        bgPaint.color = Color.parseColor("#10141E")
        canvas.drawCircle(cx, cy, r, bgPaint)
        strokePaint.color = Color.parseColor("#212838")
        strokePaint.strokeWidth = 1.5f * density
        canvas.drawCircle(cx, cy, r, strokePaint)

        // 36 diagnostic bezel ticks
        for (i in 0 until 36) {
            val angle = (i.toDouble() / 36.0) * 2.0 * PI - PI / 2.0
            val major = i % 3 == 0
            val r0 = r * (if (major) 0.84f else 0.88f)
            val r1 = r * 0.94f
            val x0 = cx + (r0 * cos(angle)).toFloat()
            val y0 = cy + (r0 * sin(angle)).toFloat()
            val x1 = cx + (r1 * cos(angle)).toFloat()
            val y1 = cy + (r1 * sin(angle)).toFloat()
            strokePaint.color = when {
                connected && i % 2 == 0 -> Color.parseColor("#10B981")
                major -> Color.parseColor("#475569")
                else -> Color.parseColor("#283142")
            }
            strokePaint.strokeWidth = (if (major) 1.8f else 1.1f) * density
            canvas.drawLine(x0, y0, x1, y1, strokePaint)
        }

        // Inner ring arc
        val ringR = r * 0.75f
        strokePaint.color = if (connected || busy) accentColor else Color.parseColor("#303B52")
        strokePaint.strokeWidth = (if (connected || busy) 3.2f else 2.0f) * density
        canvas.drawCircle(cx, cy, ringR, strokePaint)

        // Center recessed dial face
        bgPaint.color = if (connected) Color.parseColor("#10241E") else Color.parseColor("#131722")
        canvas.drawCircle(cx, cy, r * 0.68f, bgPaint)

        // Power glyph
        val gR = r * 0.21f
        val gCy = cy - r * 0.08f
        arcBounds.set(cx - gR, gCy - gR, cx + gR, gCy + gR)
        strokePaint.color = if (connected || busy) accentColor else Color.parseColor("#F1F5F9")
        strokePaint.strokeWidth = 3.4f * density
        canvas.drawArc(arcBounds, -50f, 280f, false, strokePaint)
        canvas.drawLine(cx, gCy - gR * 1.25f, cx, gCy - gR * 0.15f, strokePaint)

        // Label
        textPaint.color = if (connected || busy) accentColor else Color.parseColor("#F1F5F9")
        textPaint.textSize = 11.5f * density
        val label = when {
            busy -> "СТАРТ…"
            connected -> "ОТКЛЮЧИТЬ"
            else -> "ПОДКЛЮЧИТЬ"
        }
        canvas.drawText(label, cx, cy + r * 0.34f, textPaint)
    }
}
