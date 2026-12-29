package io.straiko.aida67

import android.graphics.drawable.Drawable
import android.view.Gravity
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.content.ContextCompat
import androidx.recyclerview.widget.RecyclerView
import com.google.android.material.materialswitch.MaterialSwitch

data class InstalledAppItem(
    val packageName: String,
    val label: String,
    val icon: Drawable?,
    val categoryBadge: String?,
    var excluded: Boolean
)

/**
 * Smooth RecyclerView adapter displaying real Android app icons, RU category badges,
 * and instant "Без VPN" switches.
 */
class AppsAdapter(
    private var items: List<InstalledAppItem>,
    private val onToggle: (InstalledAppItem, Boolean) -> Unit
) : RecyclerView.Adapter<AppsAdapter.AppVH>() {

    class AppVH(
        val root: LinearLayout,
        val icon: ImageView,
        val title: TextView,
        val subtitle: TextView,
        val badge: TextView,
        val toggle: MaterialSwitch
    ) : RecyclerView.ViewHolder(root)

    fun submitList(newItems: List<InstalledAppItem>) {
        items = newItems
        notifyDataSetChanged()
    }

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): AppVH {
        val ctx = parent.context
        val dp = { v: Int -> (v * ctx.resources.displayMetrics.density).toInt() }

        val root = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = ContextCompat.getDrawable(ctx, R.drawable.bg_card)
            setPadding(dp(12), dp(10), dp(12), dp(10))
            layoutParams = RecyclerView.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply {
                bottomMargin = dp(8)
            }
        }

        val icon = ImageView(ctx).apply {
            layoutParams = LinearLayout.LayoutParams(dp(40), dp(40)).apply {
                marginEnd = dp(12)
            }
        }

        val textCol = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }

        val title = TextView(ctx).apply {
            setTextColor(ContextCompat.getColor(ctx, R.color.text_primary))
            textSize = 14f
        }

        val badge = TextView(ctx).apply {
            setTextColor(ContextCompat.getColor(ctx, R.color.accent_seven))
            background = ContextCompat.getDrawable(ctx, R.drawable.bg_ru_badge)
            setPadding(dp(6), dp(2), dp(6), dp(2))
            textSize = 10f
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply {
                topMargin = dp(3)
            }
        }

        val subtitle = TextView(ctx).apply {
            setTextColor(ContextCompat.getColor(ctx, R.color.text_muted))
            textSize = 11f
        }

        textCol.addView(title)
        textCol.addView(subtitle)
        textCol.addView(badge)

        val toggle = MaterialSwitch(ctx)

        root.addView(icon)
        root.addView(textCol)
        root.addView(toggle)
        return AppVH(root, icon, title, subtitle, badge, toggle)
    }

    override fun onBindViewHolder(holder: AppVH, position: Int) {
        val item = items[position]
        holder.icon.setImageDrawable(item.icon)
        holder.title.text = item.label
        holder.subtitle.text = item.packageName
        if (item.categoryBadge != null) {
            holder.badge.visibility = android.view.View.VISIBLE
            holder.badge.text = item.categoryBadge
        } else {
            holder.badge.visibility = android.view.View.GONE
        }

        holder.toggle.setOnCheckedChangeListener(null)
        holder.toggle.isChecked = item.excluded
        holder.toggle.setOnCheckedChangeListener { _, isChecked ->
            item.excluded = isChecked
            onToggle(item, isChecked)
        }
        holder.root.setOnClickListener {
            holder.toggle.isChecked = !holder.toggle.isChecked
        }
    }

    override fun getItemCount(): Int = items.size
}
