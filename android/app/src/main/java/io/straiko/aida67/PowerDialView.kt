package io.straiko.aida67

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.os.SystemClock
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.min
import kotlin.math.sin

/**
 * Monochrome Comet-inspired orbital power button with continuously rotating Comet trails,
 * segmented inner orbital ring, and high-contrast inverted white active state.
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
    private val startTimeMs = SystemClock.uptimeMillis()
    private var touchInsideDial: Boolean = false

    init {
        isClickable = true
        isFocusable = true
        contentDescription = "Подключить VPN"
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        val cx = width / 2f
        val cy = height / 2f
        val d = resources.displayMetrics.density
        val r = min(width * 0.25f, height * 0.34f) + 22f * d
        val dist = hypot(event.x - cx, event.y - cy)

        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                if (dist <= r) {
                    touchInsideDial = true
                    isPressed = true
                    // Prevent parent ScrollView from stealing slight micro-movements on high-DPI screens.
                    parent?.requestDisallowInterceptTouchEvent(true)
                    invalidate()
                    return true
                }
                touchInsideDial = false
                return false
            }
            MotionEvent.ACTION_MOVE -> {
                if (touchInsideDial) {
                    val stillInside = dist <= r * 1.25f
                    if (isPressed != stillInside) {
                        isPressed = stillInside
                        invalidate()
                    }
                    return true
                }
            }
            MotionEvent.ACTION_UP -> {
                if (touchInsideDial) {
                    val fire = isPressed
                    isPressed = false
                    touchInsideDial = false
                    parent?.requestDisallowInterceptTouchEvent(false)
                    invalidate()
                    if (fire) {
                        performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
                        performClick()
                    }
                    return true
                }
            }
            MotionEvent.ACTION_CANCEL -> {
                isPressed = false
                touchInsideDial = false
                parent?.requestDisallowInterceptTouchEvent(false)
                invalidate()
            }
        }
        return super.onTouchEvent(event)
    }

    override fun performClick(): Boolean {
        return super.performClick()
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val w = (310 * resources.displayMetrics.density).toInt()
        val h = (204 * resources.displayMetrics.density).toInt()
        setMeasuredDimension(resolveSize(w, widthMeasureSpec), resolveSize(h, heightMeasureSpec))
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val cx = width / 2f
        val cy = height / 2f
        val d = resources.displayMetrics.density
        val r = min(width * 0.25f, height * 0.34f)

        val t = (SystemClock.uptimeMillis() - startTimeMs) / 1000f
        val speed = when {
            busy -> 2.35f
            connected -> 1.05f
            else -> 0.55f
        }

        // Orbit A: gently precessing tilted ellipse + orbiting Comet head & streak
        val rotADeg = -12f + 7.5f * sin(t * 0.48f * speed)
        val rxA = r * 1.92f
        val ryA = r * 0.68f
        drawOrbitWithComet(
            canvas, cx, cy, rxA, ryA, rotADeg,
            headAngle = t * 0.95f * speed,
            dir = 1f,
            orbitAlpha = if (connected) 36 else 24,
            cometAlpha = if (connected || busy) 215 else 145,
            d = d
        )

        // Orbit B: counter-precessing tilted ellipse + counter-rotating Comet head & streak
        val rotBDeg = 18f - 7.5f * cos(t * 0.39f * speed)
        val rxB = r * 1.56f
        val ryB = r * 0.94f
        drawOrbitWithComet(
            canvas, cx, cy, rxB, ryB, rotBDeg,
            headAngle = -t * 0.72f * speed + 2.1f,
            dir = -1f,
            orbitAlpha = if (connected) 26 else 16,
            cometAlpha = if (connected || busy) 175 else 110,
            d = d
        )

        // Inner full-360 rotating segmented ring
        val ringR = r + 10f * d
        arcBounds.set(cx - ringR, cy - ringR, cx + ringR, cy + ringR)
        strokePaint.color = Color.argb(if (connected) 110 else if (busy) 160 else 55, 250, 250, 250)
        strokePaint.strokeWidth = 1.15f * d
        val baseDeg = (t * 38f * speed) % 360f
        for (k in 0..2) {
            canvas.drawArc(arcBounds, baseDeg + k * 120f, 74f, false, strokePaint)
        }

        // Main circular button (with immediate tactile press feedback)
        val drawR = if (isPressed) r * 0.96f else r
        if (connected) {
            bgPaint.color = if (isPressed) Color.parseColor("#E4E4E7") else Color.parseColor("#FAFAFA")
            canvas.drawCircle(cx, cy, drawR, bgPaint)
        } else {
            bgPaint.color = if (isPressed) Color.parseColor("#232329") else Color.parseColor("#141417")
            canvas.drawCircle(cx, cy, drawR, bgPaint)
            strokePaint.color = if (busy || isPressed) Color.parseColor("#FAFAFA") else Color.parseColor("#3A3A42")
            strokePaint.strokeWidth = if (isPressed) 1.8f * d else 1.4f * d
            canvas.drawCircle(cx, cy, drawR, strokePaint)
        }

        if (busy) {
            val spinR = r + 5.5f * d
            arcBounds.set(cx - spinR, cy - spinR, cx + spinR, cy + spinR)
            strokePaint.color = Color.parseColor("#FAFAFA")
            strokePaint.strokeWidth = 1.8f * d
            canvas.drawArc(arcBounds, (t * 210f) % 360f, 120f, false, strokePaint)
        }

        val fg = if (connected) Color.parseColor("#09090B") else Color.parseColor("#FAFAFA")
        val gR = r * 0.23f
        val gCy = cy - r * 0.12f
        arcBounds.set(cx - gR, gCy - gR, cx + gR, gCy + gR)
        strokePaint.color = fg
        strokePaint.strokeWidth = 2.5f * d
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

        if (isAttachedToWindow && windowVisibility == VISIBLE) {
            postInvalidateOnAnimation()
        }
    }

    private fun drawOrbitWithComet(
        canvas: Canvas,
        cx: Float,
        cy: Float,
        rx: Float,
        ry: Float,
        rotDeg: Float,
        headAngle: Float,
        dir: Float,
        orbitAlpha: Int,
        cometAlpha: Int,
        d: Float
    ) {
        canvas.save()
        canvas.rotate(rotDeg, cx, cy)
        orbitRect.set(cx - rx, cy - ry, cx + rx, cy + ry)
        strokePaint.color = Color.argb(orbitAlpha, 250, 250, 250)
        strokePaint.strokeWidth = 1.0f * d
        canvas.drawOval(orbitRect, strokePaint)

        val segs = 14
        val span = 0.92f
        for (i in 0 until segs) {
            val t0 = i.toFloat() / segs
            val t1 = (i + 1).toFloat() / segs
            val a0 = headAngle - dir * span * (1f - t0)
            val a1 = headAngle - dir * span * (1f - t1)
            val x0 = cx + cos(a0) * rx
            val y0 = cy + sin(a0) * ry
            val x1 = cx + cos(a1) * rx
            val y1 = cy + sin(a1) * ry
            strokePaint.color = Color.argb(((t1 * t1) * cometAlpha).toInt(), 250, 250, 250)
            strokePaint.strokeWidth = (0.8f + t1 * 1.1f) * d
            canvas.drawLine(x0, y0, x1, y1, strokePaint)
        }
        val hx = cx + cos(headAngle) * rx
        val hy = cy + sin(headAngle) * ry
        bgPaint.color = Color.argb(cometAlpha / 4, 250, 250, 250)
        canvas.drawCircle(hx, hy, 3.6f * d, bgPaint)
        bgPaint.color = Color.argb(cometAlpha, 250, 250, 250)
        canvas.drawCircle(hx, hy, 1.9f * d, bgPaint)
        canvas.restore()
    }
}
