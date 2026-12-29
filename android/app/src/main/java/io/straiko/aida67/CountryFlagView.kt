package io.straiko.aida67

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.util.AttributeSet
import android.view.View
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.min
import kotlin.math.sin

/**
 * Vector-drawn colored circular country flag view for AIDA67's monochrome Comet UI.
 * Clips cleanly to a circle with a 1dp subtle border so white stripes stay crisp on dark cards.
 */
class CountryFlagView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyleAttr: Int = 0
) : View(context, attrs, defStyleAttr) {

    var countryCode: String = ""
        set(value) {
            field = value.trim().uppercase()
            invalidate()
        }

    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#FAFAFA")
        textAlign = Paint.Align.CENTER
        isFakeBoldText = true
    }
    private val clipPath = Path()
    private val shapePath = Path()

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return
        val cx = w / 2f
        val cy = h / 2f
        val r = min(w, h) / 2f - 1f

        val save = canvas.save()
        clipPath.reset()
        clipPath.addCircle(cx, cy, r, Path.Direction.CW)
        canvas.clipPath(clipPath)

        val l = cx - r
        val t = cy - r
        val d = r * 2f

        when (countryCode) {
            "PL" -> {
                bandH(canvas, l, t, d, 0f, 0.5f, 0xFFFAFAFA.toInt())
                bandH(canvas, l, t, d, 0.5f, 1f, 0xFFDC143C.toInt())
            }
            "NL" -> hTri(canvas, l, t, d, 0xFFAE1C28.toInt(), 0xFFFAFAFA.toInt(), 0xFF21468B.toInt())
            "DE" -> hTri(canvas, l, t, d, 0xFF141416.toInt(), 0xFFDD0000.toInt(), 0xFFFFCE00.toInt())
            "RU" -> hTri(canvas, l, t, d, 0xFFFAFAFA.toInt(), 0xFF0039A6.toInt(), 0xFFD52B1E.toInt())
            "RO" -> vTri(canvas, l, t, d, 0xFF002B7F.toInt(), 0xFFFCD116.toInt(), 0xFFCE1126.toInt())
            "MD" -> {
                vTri(canvas, l, t, d, 0xFF0046AE.toInt(), 0xFFFFD200.toInt(), 0xFFCC092F.toInt())
                fillPaint.color = 0xFF8C5220.toInt()
                val e = r * 0.24f
                shapePath.reset()
                shapePath.moveTo(cx, cy - e)
                shapePath.lineTo(cx + e * 0.72f, cy)
                shapePath.lineTo(cx, cy + e)
                shapePath.lineTo(cx - e * 0.72f, cy)
                shapePath.close()
                canvas.drawPath(shapePath, fillPaint)
            }
            "FI" -> {
                fillCircle(canvas, cx, cy, r, 0xFFFAFAFA.toInt())
                bandH(canvas, l, t, d, 0.41f, 0.59f, 0xFF003580.toInt())
                bandV(canvas, l, t, d, 0.29f, 0.47f, 0xFF003580.toInt())
            }
            "SE" -> {
                fillCircle(canvas, cx, cy, r, 0xFF006AA7.toInt())
                bandH(canvas, l, t, d, 0.42f, 0.58f, 0xFFFECC00.toInt())
                bandV(canvas, l, t, d, 0.30f, 0.46f, 0xFFFECC00.toInt())
            }
            "JP" -> {
                fillCircle(canvas, cx, cy, r, 0xFFFAFAFA.toInt())
                fillCircle(canvas, cx, cy, r * 0.44f, 0xFFBC002D.toInt())
            }
            "US" -> {
                val stripes = 9
                for (i in 0 until stripes) {
                    val col = if (i % 2 == 0) 0xFFB22234.toInt() else 0xFFFAFAFA.toInt()
                    bandH(canvas, l, t, d, i.toFloat() / stripes, (i + 1).toFloat() / stripes, col)
                }
                fillPaint.color = 0xFF3C3B6E.toInt()
                canvas.drawRect(l, t, l + d * 0.54f, t + d * 0.53f, fillPaint)
                fillPaint.color = 0xFFFAFAFA.toInt()
                for (row in 0..2) {
                    for (col in 0..2) {
                        canvas.drawCircle(
                            l + d * (0.20f + col * 0.11f),
                            t + d * (0.22f + row * 0.11f),
                            (r * 0.065f).coerceAtLeast(1.2f),
                            fillPaint
                        )
                    }
                }
            }
            "AE" -> {
                hTri(canvas, l, t, d, 0xFF00732F.toInt(), 0xFFFAFAFA.toInt(), 0xFF141416.toInt())
                bandV(canvas, l, t, d, 0f, 0.32f, 0xFFD91C24.toInt())
            }
            "KZ" -> {
                fillCircle(canvas, cx, cy, r, 0xFF00AFCA.toInt())
                fillCircle(canvas, cx, cy - r * 0.06f, r * 0.26f, 0xFFFEC50C.toInt())
                strokePaint.color = 0xFFFEC50C.toInt()
                strokePaint.strokeWidth = (r * 0.12f).coerceAtLeast(2f)
                shapePath.reset()
                shapePath.moveTo(cx - r * 0.42f, cy + r * 0.28f)
                shapePath.lineTo(cx, cy + r * 0.40f)
                shapePath.lineTo(cx + r * 0.42f, cy + r * 0.28f)
                canvas.drawPath(shapePath, strokePaint)
            }
            "TR" -> {
                fillCircle(canvas, cx, cy, r, 0xFFE30A17.toInt())
                fillCircle(canvas, cx - r * 0.14f, cy, r * 0.36f, 0xFFFAFAFA.toInt())
                fillCircle(canvas, cx - r * 0.04f, cy, r * 0.29f, 0xFFE30A17.toInt())
                drawStar(canvas, cx + r * 0.30f, cy, r * 0.19f, 0xFFFAFAFA.toInt())
            }
            "AR" -> {
                hTri(canvas, l, t, d, 0xFF74ACDF.toInt(), 0xFFFAFAFA.toInt(), 0xFF74ACDF.toInt())
                fillCircle(canvas, cx, cy, r * 0.20f, 0xFFF6B40E.toInt())
            }
            "EU" -> {
                fillCircle(canvas, cx, cy, r, 0xFF003399.toInt())
                fillPaint.color = 0xFFFFCC00.toInt()
                val ring = r * 0.62f
                val dot = (r * 0.085f).coerceAtLeast(1.5f)
                for (i in 0 until 12) {
                    val a = (i / 12.0) * 2.0 * PI - PI / 2.0
                    canvas.drawCircle(
                        cx + (ring * cos(a)).toFloat(),
                        cy + (ring * sin(a)).toFloat(),
                        dot,
                        fillPaint
                    )
                }
            }
            "UA" -> {
                bandH(canvas, l, t, d, 0f, 0.5f, 0xFF0057B7.toInt())
                bandH(canvas, l, t, d, 0.5f, 1f, 0xFFFFD700.toInt())
            }
            "FR" -> vTri(canvas, l, t, d, 0xFF002395.toInt(), 0xFFFAFAFA.toInt(), 0xFFED2939.toInt())
            "GB", "UK" -> {
                fillCircle(canvas, cx, cy, r, 0xFF012169.toInt())
                strokePaint.color = 0xFFFAFAFA.toInt()
                strokePaint.strokeWidth = r * 0.26f
                canvas.drawLine(l, t, l + d, t + d, strokePaint)
                canvas.drawLine(l + d, t, l, t + d, strokePaint)
                strokePaint.color = 0xFFC8102E.toInt()
                strokePaint.strokeWidth = r * 0.12f
                canvas.drawLine(l, t, l + d, t + d, strokePaint)
                canvas.drawLine(l + d, t, l, t + d, strokePaint)
                bandH(canvas, l, t, d, 0.39f, 0.61f, 0xFFFAFAFA.toInt())
                bandV(canvas, l, t, d, 0.39f, 0.61f, 0xFFFAFAFA.toInt())
                bandH(canvas, l, t, d, 0.435f, 0.565f, 0xFFC8102E.toInt())
                bandV(canvas, l, t, d, 0.435f, 0.565f, 0xFFC8102E.toInt())
            }
            "CH" -> {
                fillCircle(canvas, cx, cy, r, 0xFFD52B1E.toInt())
                fillPaint.color = 0xFFFAFAFA.toInt()
                val cw = r * 0.22f
                val cl = r * 0.54f
                canvas.drawRect(cx - cl, cy - cw, cx + cl, cy + cw, fillPaint)
                canvas.drawRect(cx - cw, cy - cl, cx + cw, cy + cl, fillPaint)
            }
            "AUTO" -> {
                fillCircle(canvas, cx, cy, r, 0xFF2B7AE8.toInt())
                drawStar(canvas, cx, cy, r * 0.48f, 0xFFFAFAFA.toInt())
            }
            "LTE" -> {
                fillCircle(canvas, cx, cy, r, 0xFF24242D.toInt())
                fillPaint.color = 0xFFFAFAFA.toInt()
                val barW = (r * 0.16f).coerceAtLeast(2f)
                val baseY = cy + r * 0.42f
                for (i in 0..3) {
                    val bx = cx - r * 0.44f + i * (barW + r * 0.11f)
                    val bh = r * (0.24f + i * 0.20f)
                    canvas.drawRect(bx, baseY - bh, bx + barW, baseY, fillPaint)
                }
            }
            else -> {
                fillCircle(canvas, cx, cy, r, 0xFF1C1C21.toInt())
                val label = countryCode.take(3).ifEmpty { "?" }
                textPaint.textSize = r * 0.65f
                val yOff = (textPaint.descent() + textPaint.ascent()) / 2f
                canvas.drawText(label, cx, cy - yOff, textPaint)
            }
        }

        canvas.restoreToCount(save)

        // Subtle outer ring keeps white flag sections crisp against dark backgrounds.
        strokePaint.color = Color.argb(46, 255, 255, 255)
        strokePaint.strokeWidth = resources.displayMetrics.density
        canvas.drawCircle(cx, cy, r, strokePaint)
    }

    private fun fillCircle(canvas: Canvas, cx: Float, cy: Float, r: Float, color: Int) {
        fillPaint.color = color
        canvas.drawCircle(cx, cy, r, fillPaint)
    }

    private fun bandH(canvas: Canvas, l: Float, t: Float, d: Float, y0: Float, y1: Float, color: Int) {
        fillPaint.color = color
        canvas.drawRect(l, t + d * y0, l + d, t + d * y1, fillPaint)
    }

    private fun bandV(canvas: Canvas, l: Float, t: Float, d: Float, x0: Float, x1: Float, color: Int) {
        fillPaint.color = color
        canvas.drawRect(l + d * x0, t, l + d * x1, t + d, fillPaint)
    }

    private fun hTri(canvas: Canvas, l: Float, t: Float, d: Float, c1: Int, c2: Int, c3: Int) {
        bandH(canvas, l, t, d, 0f, 1f / 3f, c1)
        bandH(canvas, l, t, d, 1f / 3f, 2f / 3f, c2)
        bandH(canvas, l, t, d, 2f / 3f, 1f, c3)
    }

    private fun vTri(canvas: Canvas, l: Float, t: Float, d: Float, c1: Int, c2: Int, c3: Int) {
        bandV(canvas, l, t, d, 0f, 1f / 3f, c1)
        bandV(canvas, l, t, d, 1f / 3f, 2f / 3f, c2)
        bandV(canvas, l, t, d, 2f / 3f, 1f, c3)
    }

    private fun drawStar(canvas: Canvas, cx: Float, cy: Float, outerR: Float, color: Int) {
        val innerR = outerR * 0.42f
        shapePath.reset()
        for (i in 0 until 10) {
            val rad = if (i % 2 == 0) outerR else innerR
            val a = -PI / 2.0 + i * (PI / 5.0)
            val px = cx + (rad * cos(a)).toFloat()
            val py = cy + (rad * sin(a)).toFloat()
            if (i == 0) shapePath.moveTo(px, py) else shapePath.lineTo(px, py)
        }
        shapePath.close()
        fillPaint.color = color
        canvas.drawPath(shapePath, fillPaint)
    }
}
