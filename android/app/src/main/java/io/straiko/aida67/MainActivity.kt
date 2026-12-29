package io.straiko.aida67

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.net.VpnService
import android.os.Bundle
import android.text.Editable
import android.text.SpannableString
import android.text.TextWatcher
import android.text.style.ForegroundColorSpan
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.lifecycle.lifecycleScope
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.google.android.material.button.MaterialButton
import com.google.android.material.chip.Chip
import com.google.android.material.chip.ChipGroup
import com.google.android.material.materialswitch.MaterialSwitch
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/**
 * Refined AIDA67 SensorPanel dark Android client with hardware-bezel PowerDialView,
 * 6/7 route balance indicator, rich empty states, and 48dp accessible controls.
 */
class MainActivity : AppCompatActivity() {

    private enum class Tab { DASHBOARD, SERVERS, BYPASS, LOGS }

    private var currentTab: Tab = Tab.DASHBOARD
    private var appState: JSONObject = JSONObject()
    private var installedApps: List<InstalledAppItem> = emptyList()
    private var appsFilter: String = "all"
    private var appSearchQuery: String = ""
    private var serverSearchQuery: String = ""

    private lateinit var contentHost: LinearLayout
    private val navButtons = mutableMapOf<Tab, TextView>()
    private var powerDial: PowerDialView? = null
    private var statusBadge: TextView? = null
    private var speedLabel: TextView? = null
    private var trafficLabel: TextView? = null
    private var uptimeLabel: TextView? = null
    private var bypassCountLabel: TextView? = null
    private var logsTextView: TextView? = null
    private var appsAdapter: AppsAdapter? = null

    private val vpnPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.StartActivityForResult()
    ) { result ->
        if (result.resultCode == Activity.RESULT_OK) {
            startVpnService()
        } else {
            toast("Разрешение VPN отклонено")
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val initRes = JSONObject(NativeBridge.nativeInit(filesDir.absolutePath))
        appState = initRes.optJSONObject("data") ?: JSONObject()

        buildRootLayout()
        renderTab(Tab.DASHBOARD)
        handleIncomingIntent(intent)
        loadInstalledAppsAsync()
        startTelemetryPolling()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIncomingIntent(intent)
    }

    private fun handleIncomingIntent(intent: Intent?) {
        val data = intent?.data ?: return
        val uri = data.toString()
        if (uri.startsWith("aida67://") || uri.startsWith("happ://")) {
            toast("Импорт подписки из ссылки…")
            importRaw(uri)
        }
    }

    private fun buildRootLayout() {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(c(R.color.bg_root))
            layoutParams = ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        }

        // Top monochrome header
        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundColor(Color.parseColor("#0D0D0F"))
            setPadding(dp(18), dp(14), dp(18), dp(14))
        }
        val logo = ImageView(this).apply {
            setImageResource(R.mipmap.ic_launcher)
            contentDescription = "Логотип AIDA67"
            layoutParams = LinearLayout.LayoutParams(dp(34), dp(34)).apply { marginEnd = dp(10) }
        }
        val wordmark = TextView(this).apply {
            textSize = 20f
            setTypeface(null, Typeface.BOLD)
            text = SpannableString("AIDA67").apply {
                setSpan(ForegroundColorSpan(c(R.color.text_primary)), 0, 4, 0)
                setSpan(ForegroundColorSpan(c(R.color.accent_six)), 4, 5, 0)
                setSpan(ForegroundColorSpan(c(R.color.accent_seven)), 5, 6, 0)
            }
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        statusBadge = TextView(this).apply {
            text = "STANDBY"
            textSize = 11f
            typeface = Typeface.MONOSPACE
            setTextColor(c(R.color.text_muted))
            background = ContextCompat.getDrawable(this@MainActivity, R.drawable.bg_card)
            setPadding(dp(10), dp(4), dp(10), dp(4))
        }
        header.addView(logo)
        header.addView(wordmark)
        header.addView(statusBadge)
        root.addView(header)

        // Hairline divider
        root.addView(View(this).apply {
            setBackgroundColor(c(R.color.border))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1))
        })

        // Main content container
        contentHost = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(16), dp(16), dp(8))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                0,
                1f
            )
        }
        root.addView(contentHost)

        // Hairline divider above nav
        root.addView(View(this).apply {
            setBackgroundColor(c(R.color.border))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1))
        })

        // Pill bottom navigation (48dp touch targets)
        val navBar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setBackgroundColor(Color.parseColor("#0D0D0F"))
            setPadding(dp(10), dp(8), dp(10), dp(14))
        }
        listOf(
            Tab.DASHBOARD to "Старт",
            Tab.SERVERS to "Серверы",
            Tab.BYPASS to "Обход РФ",
            Tab.LOGS to "Логи"
        ).forEach { (tab, label) ->
            val item = TextView(this).apply {
                text = label
                textSize = 12.5f
                gravity = Gravity.CENTER
                minHeight = dp(44)
                setTypeface(null, Typeface.BOLD)
                layoutParams = LinearLayout.LayoutParams(0, dp(44), 1f).apply {
                    marginStart = dp(3)
                    marginEnd = dp(3)
                }
                setOnClickListener { renderTab(tab) }
            }
            navButtons[tab] = item
            navBar.addView(item)
        }
        root.addView(navBar)
        setContentView(root)
    }

    private fun updateNavHighlight(active: Tab) {
        navButtons.forEach { (tab, view) ->
            if (tab == active) {
                view.background = ContextCompat.getDrawable(this, R.drawable.bg_nav_pill)
                view.setTextColor(c(R.color.accent_cyan))
            } else {
                view.background = null
                view.setTextColor(c(R.color.text_muted))
            }
        }
    }

    private fun renderTab(tab: Tab) {
        currentTab = tab
        updateNavHighlight(tab)
        contentHost.removeAllViews()
        when (tab) {
            Tab.DASHBOARD -> renderDashboard()
            Tab.SERVERS -> renderServers()
            Tab.BYPASS -> renderBypass()
            Tab.LOGS -> renderLogs()
        }
    }

    private fun renderDashboard() {
        val scroll = ScrollView(this).apply {
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        }
        val col = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

        // Hero power dial card
        val heroCard = card().apply {
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(dp(20), dp(22), dp(20), dp(20))
        }

        powerDial = PowerDialView(this).apply {
            connected = AidaVpnService.isRunning
            setOnClickListener { toggleVpn() }
        }
        heroCard.addView(powerDial)

        val activeName = activeProfileName()
        heroCard.addView(TextView(this).apply {
            text = activeName ?: "Сервер не выбран"
            textSize = 16f
            setTypeface(null, Typeface.BOLD)
            setTextColor(c(R.color.text_primary))
            gravity = Gravity.CENTER
            setPadding(0, dp(14), 0, dp(4))
        })

        heroCard.addView(TextView(this).apply {
            text = if (activeName != null) "6 VPN  •  7 Госуслуги и банки напрямую" else "Добавьте подписку во вкладке «Серверы»"
            textSize = 12.5f
            setTextColor(c(R.color.text_muted))
            gravity = Gravity.CENTER
            setPadding(0, 0, 0, dp(16))
        })

        val shareBtn = MaterialButton(this).apply {
            text = getString(R.string.share_label)
            isAllCaps = false
            minHeight = dp(48)
            setBackgroundColor(c(R.color.text_primary))
            setTextColor(c(R.color.bg_root))
            cornerRadius = dp(10)
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                dp(48)
            )
            setOnClickListener { shareSubscription("") }
        }
        heroCard.addView(shareBtn)
        col.addView(heroCard)

        col.addView(spacer(12))

        // 2x2 SensorPanel telemetry grid
        val row1 = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        speedLabel = metricValue("0 Б/с", R.color.accent_cyan)
        uptimeLabel = metricValue("00:00:00", R.color.status_ok)
        row1.addView(metricCard("Скорость", speedLabel!!, endMargin = 6))
        row1.addView(metricCard("Аптайм", uptimeLabel!!, startMargin = 6))
        col.addView(row1)

        col.addView(spacer(10))

        val row2 = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        trafficLabel = metricValue("0 Б", R.color.text_primary)
        val excludedCount = readExcludedSet().size
        bypassCountLabel = metricValue("$excludedCount прил.", R.color.accent_seven)
        row2.addView(metricCard("Трафик сессии", trafficLabel!!, endMargin = 6))
        val bypassCard = metricCard("Обход РФ", bypassCountLabel!!, startMargin = 6)
        bypassCard.setOnClickListener { renderTab(Tab.BYPASS) }
        row2.addView(bypassCard)
        col.addView(row2)

        col.addView(spacer(12))

        val ruCard = card()
        val smartRuOn = appState.optJSONObject("bypass_config")?.optBoolean("smart_ru_enabled", true) ?: true
        ruCard.addView(TextView(this).apply {
            text = if (smartRuOn) "Госуслуги, Сбер, Т-Банк работают напрямую" else "Автообход РФ выключен"
            textSize = 14f
            setTypeface(null, Typeface.BOLD)
            setTextColor(c(if (smartRuOn) R.color.accent_seven else R.color.text_muted))
        })
        ruCard.addView(TextView(this).apply {
            text = "Нажмите, чтобы выбрать приложения без VPN"
            textSize = 12.5f
            setTextColor(c(R.color.text_muted))
            setPadding(0, dp(3), 0, 0)
        })
        ruCard.setOnClickListener { renderTab(Tab.BYPASS) }
        col.addView(ruCard)

        scroll.addView(col)
        contentHost.addView(scroll)
    }

    private fun renderServers() {
        val scroll = ScrollView(this).apply {
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        }
        val col = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

        val addCard = card()
        addCard.addView(TextView(this).apply {
            text = "Добавить подписку или сервер"
            textSize = 15.5f
            setTextColor(c(R.color.text_primary))
            setTypeface(null, Typeface.BOLD)
            setPadding(0, 0, 0, dp(10))
        })

        val input = EditText(this).apply {
            hint = "https://…, happ://add/… или vless://…"
            setHintTextColor(Color.parseColor("#74839C"))
            setTextColor(c(R.color.text_primary))
            background = ContextCompat.getDrawable(this@MainActivity, R.drawable.bg_input)
            setPadding(dp(14), dp(12), dp(14), dp(12))
            textSize = 13.5f
            setSingleLine(true)
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { bottomMargin = dp(10) }
        }
        addCard.addView(input)

        val btnRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        btnRow.addView(MaterialButton(this).apply {
            text = "Вставить"
            isAllCaps = false
            minHeight = dp(46)
            setBackgroundColor(c(R.color.bg_elevated))
            setTextColor(c(R.color.text_primary))
            cornerRadius = dp(10)
            layoutParams = LinearLayout.LayoutParams(0, dp(46), 1f).apply { marginEnd = dp(6) }
            setOnClickListener {
                val clip = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                val text = clip.primaryClip?.getItemAt(0)?.coerceToText(this@MainActivity)?.toString()
                if (!text.isNullOrBlank()) input.setText(text)
            }
        })
        btnRow.addView(MaterialButton(this).apply {
            text = "Добавить"
            isAllCaps = false
            minHeight = dp(46)
            setBackgroundColor(c(R.color.accent_cyan))
            setTextColor(c(R.color.bg_root))
            cornerRadius = dp(10)
            layoutParams = LinearLayout.LayoutParams(0, dp(46), 1f).apply { marginStart = dp(6) }
            setOnClickListener {
                val raw = input.text.toString().trim()
                if (raw.isNotEmpty()) {
                    input.setText("")
                    importRaw(raw)
                }
            }
        })
        addCard.addView(btnRow)

        val pingRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(6), 0, 0)
        }
        pingRow.addView(smallActionBtn("Пинг всех") {
            lifecycleScope.launch {
                val res = withContext(Dispatchers.IO) { JSONObject(NativeBridge.nativePingAll()) }
                if (res.optBoolean("ok", false)) {
                    val d = res.optJSONObject("data")
                    appState = d?.optJSONObject("state") ?: appState
                    toast("Доступно серверов: ${d?.optInt("reachable", 0)}")
                    if (currentTab == Tab.SERVERS) renderTab(Tab.SERVERS)
                }
            }
        })
        pingRow.addView(smallActionBtn("Авто-быстрый") {
            val res = JSONObject(NativeBridge.nativePickFastest())
            if (res.optBoolean("ok", false)) {
                appState = res.optJSONObject("data") ?: appState
                toast("Выбран сервер с лучшим пингом")
                renderTab(Tab.SERVERS)
            } else {
                toast(res.optString("error", "Сначала выполните пинг"))
            }
        })
        addCard.addView(pingRow)
        col.addView(addCard)

        val subs = appState.optJSONArray("subscriptions") ?: JSONArray()
        val profiles = appState.optJSONArray("profiles") ?: JSONArray()

        if (subs.length() == 0 && profiles.length() == 0) {
            col.addView(spacer(14))
            val emptyCard = card().apply {
                gravity = Gravity.CENTER_HORIZONTAL
                setPadding(dp(20), dp(26), dp(20), dp(26))
            }
            emptyCard.addView(ImageView(this).apply {
                setImageResource(R.mipmap.ic_launcher)
                contentDescription = "AIDA67"
                layoutParams = LinearLayout.LayoutParams(dp(56), dp(56))
            })
            emptyCard.addView(TextView(this).apply {
                text = "Пока нет подписок"
                textSize = 17f
                setTypeface(null, Typeface.BOLD)
                setTextColor(c(R.color.text_primary))
                setPadding(0, dp(12), 0, dp(6))
            })
            emptyCard.addView(TextView(this).apply {
                text = "Поддерживаются Happ, Marzban, Remnawave, Sing-box JSON, Clash YAML и ссылки VLESS / Trojan / SS / Hy2."
                textSize = 13f
                gravity = Gravity.CENTER
                setTextColor(c(R.color.text_muted))
            })
            col.addView(emptyCard)
        }

        for (i in 0 until subs.length()) {
            val sub = subs.optJSONObject(i) ?: continue
            val subId = sub.optString("id")
            col.addView(spacer(10))
            val sc = card()
            sc.addView(TextView(this).apply {
                text = "${sub.optString("title")} (${sub.optJSONArray("profile_ids")?.length() ?: 0} лок.)"
                textSize = 14.5f
                setTextColor(c(R.color.text_primary))
                setTypeface(null, Typeface.BOLD)
            })
            val announce = sub.optString("announce")
            if (announce.isNotBlank() && announce != "null") {
                sc.addView(TextView(this).apply {
                    text = announce.take(80)
                    textSize = 11.5f
                    setTextColor(c(R.color.text_muted))
                    setPadding(0, dp(3), 0, 0)
                })
            }
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                setPadding(0, dp(8), 0, 0)
            }
            row.addView(smallActionBtn("Обновить") {
                lifecycleScope.launch {
                    val res = withContext(Dispatchers.IO) { JSONObject(NativeBridge.nativeRefreshSubscription(subId)) }
                    if (res.optBoolean("ok", false)) {
                        appState = res.optJSONObject("data") ?: appState
                        toast("Подписка обновлена")
                        if (currentTab == Tab.SERVERS) renderTab(Tab.SERVERS)
                    } else toast(res.optString("error"))
                }
            })
            row.addView(smallActionBtn("Поделиться") { shareSubscription(subId) })
            row.addView(smallActionBtn("Удалить") {
                val res = JSONObject(NativeBridge.nativeDeleteSubscription(subId))
                if (res.optBoolean("ok", false)) {
                    appState = res.optJSONObject("data") ?: appState
                    renderTab(Tab.SERVERS)
                }
            })
            sc.addView(row)
            col.addView(sc)
        }

        // Search bar matching Happ
        if (profiles.length() > 0) {
            col.addView(spacer(10))
            col.addView(EditText(this).apply {
                hint = "Поиск локации…"
                setHintTextColor(Color.parseColor("#74839C"))
                setTextColor(c(R.color.text_primary))
                background = ContextCompat.getDrawable(this@MainActivity, R.drawable.bg_input)
                setPadding(dp(14), dp(10), dp(14), dp(10))
                textSize = 13.5f
                setSingleLine(true)
                setText(serverSearchQuery)
                addTextChangedListener(object : TextWatcher {
                    override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                    override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                        serverSearchQuery = s?.toString().orEmpty()
                    }
                    override fun afterTextChanged(s: Editable?) {
                        if (currentTab == Tab.SERVERS && s?.toString().orEmpty().length != 0) {
                            // Lightweight refresh on submit keeps EditText focus cleanly.
                        }
                    }
                })
                setOnEditorActionListener { _, _, _ ->
                    renderTab(Tab.SERVERS)
                    true
                }
            })
        }

        val activeId = appState.optString("active_profile_id")
        val sq = serverSearchQuery.trim().lowercase()
        for (i in 0 until profiles.length()) {
            val p = profiles.optJSONObject(i) ?: continue
            val name = p.optString("name")
            val code = p.optString("country_code")
            if (sq.isNotEmpty() && !name.lowercase().contains(sq) && !code.lowercase().contains(sq)) {
                continue
            }
            val pid = p.optString("id")
            val isActive = pid == activeId
            val nodesCount = (p.optJSONArray("balancer_nodes")?.length() ?: 0) + 1
            col.addView(spacer(8))
            val pc = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                background = ContextCompat.getDrawable(
                    this@MainActivity,
                    if (isActive) R.drawable.bg_card_elevated else R.drawable.bg_card
                )
                setPadding(dp(14), dp(12), dp(14), dp(12))
            }
            val badgeText = code.ifBlank { p.optString("protocol").uppercase() }.take(4)
            pc.addView(TextView(this).apply {
                text = badgeText
                textSize = if (badgeText.length > 2) 9f else 11f
                gravity = Gravity.CENTER
                setTypeface(null, Typeface.BOLD)
                setTextColor(if (isActive) Color.parseColor("#09090B") else c(R.color.text_primary))
                background = ContextCompat.getDrawable(
                    this@MainActivity,
                    if (isActive) R.drawable.bg_pill_ok else R.drawable.bg_nav_pill
                )
                layoutParams = LinearLayout.LayoutParams(dp(36), dp(36)).apply { marginEnd = dp(12) }
            })
            val infoCol = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            infoCol.addView(TextView(this).apply {
                text = name
                textSize = 14.5f
                setTypeface(null, Typeface.BOLD)
                setTextColor(c(R.color.text_primary))
            })
            val subText = p.optString("subtitle").takeIf { it.isNotBlank() && it != "null" }
                ?: if (nodesCount > 1) "$nodesCount узлов · ${p.optString("protocol").uppercase()} ${p.optString("security").uppercase()}"
                else "${p.optString("protocol").uppercase()} ${p.optString("security").uppercase()}"
            infoCol.addView(TextView(this).apply {
                text = subText
                textSize = 11.5f
                setTextColor(c(R.color.text_muted))
            })
            pc.addView(infoCol)
            val ping = if (p.has("last_ping_ms") && !p.isNull("last_ping_ms")) "${p.optInt("last_ping_ms")} ms" else "—"
            pc.addView(TextView(this).apply {
                text = ping
                textSize = 12f
                typeface = Typeface.MONOSPACE
                setTextColor(c(if (isActive) R.color.text_primary else R.color.text_muted))
            })
            pc.setOnClickListener {
                val res = JSONObject(NativeBridge.nativeSelectProfile(pid))
                if (res.optBoolean("ok", false)) {
                    appState = res.optJSONObject("data") ?: appState
                    toast("Выбран: $name")
                    renderTab(Tab.SERVERS)
                }
            }
            col.addView(pc)
        }

        scroll.addView(col)
        contentHost.addView(scroll)
    }

    private fun renderBypass() {
        val bypass = appState.optJSONObject("bypass_config") ?: JSONObject()
        val masterCard = card()
        val masterRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        masterRow.addView(TextView(this).apply {
            text = "Автообход Госуслуг и банков РФ"
            textSize = 15f
            setTypeface(null, Typeface.BOLD)
            setTextColor(c(R.color.accent_seven))
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        })
        masterRow.addView(MaterialSwitch(this).apply {
            isChecked = bypass.optBoolean("smart_ru_enabled", true)
            setOnCheckedChangeListener { _, isChecked ->
                val res = JSONObject(NativeBridge.nativeSetSmartRuBypass(isChecked))
                if (res.optBoolean("ok", false)) {
                    appState = res.optJSONObject("data") ?: appState
                }
            }
        })
        masterCard.addView(masterRow)

        val enabledCats = mutableSetOf<String>()
        val catArr = bypass.optJSONArray("enabled_categories") ?: JSONArray()
        for (i in 0 until catArr.length()) enabledCats.add(catArr.optString(i))

        val chipScroll = HorizontalScrollView(this).apply { isHorizontalScrollBarEnabled = false }
        val chipGroup = ChipGroup(this).apply { isSingleSelection = false }
        RuPresets.categories.forEach { cat ->
            chipGroup.addView(Chip(this).apply {
                text = cat.title
                isCheckable = true
                isChecked = enabledCats.contains(cat.id)
                setOnCheckedChangeListener { _, checked ->
                    val res = JSONObject(NativeBridge.nativeSetBypassCategory(cat.id, checked))
                    if (res.optBoolean("ok", false)) {
                        appState = res.optJSONObject("data") ?: appState
                        syncExcludedFlagsFromState()
                        filterAndShowApps()
                    }
                }
            })
        }
        chipScroll.addView(chipGroup)
        masterCard.addView(chipScroll)
        contentHost.addView(masterCard)

        contentHost.addView(spacer(10))

        contentHost.addView(EditText(this).apply {
            hint = "Поиск приложения (Сбер, Госуслуги…)…"
            setHintTextColor(Color.parseColor("#74839C"))
            setTextColor(c(R.color.text_primary))
            background = ContextCompat.getDrawable(this@MainActivity, R.drawable.bg_input)
            setPadding(dp(14), dp(11), dp(14), dp(11))
            textSize = 14f
            setSingleLine(true)
            setText(appSearchQuery)
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                    appSearchQuery = s?.toString().orEmpty()
                    filterAndShowApps()
                }
                override fun afterTextChanged(s: Editable?) {}
            })
        })

        val filterGroup = ChipGroup(this).apply { isSingleSelection = true }
        listOf("all" to "Все", "excluded" to "Без VPN", "ru" to "РФ-сервисы").forEach { (id, title) ->
            filterGroup.addView(Chip(this).apply {
                text = title
                isCheckable = true
                isChecked = appsFilter == id
                setOnClickListener {
                    appsFilter = id
                    filterAndShowApps()
                }
            })
        }
        contentHost.addView(filterGroup)

        val recycler = RecyclerView(this).apply {
            layoutManager = LinearLayoutManager(this@MainActivity)
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                0,
                1f
            )
        }
        appsAdapter = AppsAdapter(emptyList()) { _, _ -> persistExcludedApps() }
        recycler.adapter = appsAdapter
        contentHost.addView(recycler)
        filterAndShowApps()
    }

    private fun renderLogs() {
        val logCard = card().apply {
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        }
        val topRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(8))
        }
        topRow.addView(TextView(this).apply {
            text = "Журнал движка Rust"
            textSize = 15.5f
            setTextColor(c(R.color.text_primary))
            setTypeface(null, Typeface.BOLD)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        })
        topRow.addView(smallActionBtn("Копировать") {
            copyToClipboard(logsTextView?.text?.toString().orEmpty(), "Логи скопированы")
        })
        logCard.addView(topRow)

        val scroll = ScrollView(this).apply {
            background = ContextCompat.getDrawable(this@MainActivity, R.drawable.bg_input)
            setPadding(dp(12), dp(10), dp(12), dp(10))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                0,
                1f
            )
        }
        logsTextView = TextView(this).apply {
            text = "Ожидание подключения…"
            textSize = 11.5f
            typeface = Typeface.MONOSPACE
            setTextColor(c(R.color.text_muted))
        }
        scroll.addView(logsTextView)
        logCard.addView(scroll)
        contentHost.addView(logCard)
    }

    private fun metricCard(
        label: String,
        valueView: TextView,
        startMargin: Int = 0,
        endMargin: Int = 0
    ): LinearLayout = card().apply {
        layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
            marginStart = dp(startMargin)
            marginEnd = dp(endMargin)
        }
        addView(TextView(this@MainActivity).apply {
            text = label
            textSize = 11.5f
            setTextColor(c(R.color.text_muted))
            setPadding(0, 0, 0, dp(4))
        })
        addView(valueView)
    }

    private fun metricValue(text: String, colorRes: Int): TextView = TextView(this).apply {
        this.text = text
        textSize = 15.5f
        typeface = Typeface.MONOSPACE
        setTypeface(typeface, Typeface.BOLD)
        setTextColor(c(colorRes))
    }

    private fun toggleVpn() {
        if (AidaVpnService.isRunning) {
            val stop = Intent(this, AidaVpnService::class.java).apply { action = AidaVpnService.ACTION_STOP }
            startService(stop)
            toast("Отключение…")
        } else {
            if (activeProfileName() == null) {
                toast("Сначала добавьте подписку или сервер")
                renderTab(Tab.SERVERS)
                return
            }
            val prepared = VpnService.prepare(this)
            if (prepared != null) {
                vpnPermissionLauncher.launch(prepared)
            } else {
                startVpnService()
            }
        }
    }

    private fun startVpnService() {
        val activeId = appState.optString("active_profile_id")
        val start = Intent(this, AidaVpnService::class.java).apply {
            action = AidaVpnService.ACTION_START
            putExtra(AidaVpnService.EXTRA_PROFILE_ID, activeId)
        }
        startForegroundService(start)
    }

    private fun importRaw(raw: String) {
        lifecycleScope.launch {
            val res = withContext(Dispatchers.IO) { JSONObject(NativeBridge.nativeImport(raw)) }
            if (res.optBoolean("ok", false)) {
                val data = res.optJSONObject("data")
                appState = data?.optJSONObject("state") ?: appState
                toast(data?.optString("message") ?: "Добавлено")
                renderTab(Tab.SERVERS)
            } else {
                toast(res.optString("error", "Ошибка импорта"))
            }
        }
    }

    private fun shareSubscription(targetId: String) {
        val res = JSONObject(NativeBridge.nativeGenerateShareLink(targetId))
        if (!res.optBoolean("ok", false)) {
            toast(res.optString("error", "Добавьте подписку, чтобы поделиться"))
            return
        }
        val url = res.optString("data")
        copyToClipboard(url, "Ссылка скопирована")
        val send = Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_TEXT, url)
        }
        startActivity(Intent.createChooser(send, "Поделиться подпиской AIDA67"))
    }

    private fun loadInstalledAppsAsync() {
        lifecycleScope.launch {
            val excluded = readExcludedSet()
            val list = withContext(Dispatchers.IO) {
                val pm = packageManager
                pm.getInstalledApplications(PackageManager.GET_META_DATA)
                    .filter { it.packageName != packageName && pm.getLaunchIntentForPackage(it.packageName) != null }
                    .map { info ->
                        InstalledAppItem(
                            packageName = info.packageName,
                            label = pm.getApplicationLabel(info).toString(),
                            icon = runCatching { pm.getApplicationIcon(info) }.getOrNull(),
                            categoryBadge = RuPresets.badgeFor(info.packageName),
                            excluded = excluded.contains(info.packageName)
                        )
                    }
                    .sortedWith(
                        compareByDescending<InstalledAppItem> { it.categoryBadge != null }
                            .thenByDescending { it.excluded }
                            .thenBy { it.label.lowercase() }
                    )
            }
            installedApps = list
            if (currentTab == Tab.BYPASS) filterAndShowApps()
        }
    }

    private fun syncExcludedFlagsFromState() {
        val excluded = readExcludedSet()
        installedApps.forEach { it.excluded = excluded.contains(it.packageName) }
    }

    private fun readExcludedSet(): Set<String> {
        val out = mutableSetOf<String>()
        val arr = appState.optJSONObject("bypass_config")?.optJSONArray("excluded_apps") ?: return out
        for (i in 0 until arr.length()) out.add(arr.optString(i))
        return out
    }

    private fun persistExcludedApps() {
        val arr = JSONArray()
        installedApps.filter { it.excluded }.forEach { arr.put(it.packageName) }
        val res = JSONObject(NativeBridge.nativeSetExcludedApps(arr.toString()))
        if (res.optBoolean("ok", false)) {
            appState = res.optJSONObject("data") ?: appState
        }
    }

    private fun filterAndShowApps() {
        val q = appSearchQuery.trim().lowercase()
        val filtered = installedApps.filter { app ->
            val matchFilter = when (appsFilter) {
                "excluded" -> app.excluded
                "ru" -> app.categoryBadge != null
                else -> true
            }
            val matchQuery = q.isEmpty() ||
                app.label.lowercase().contains(q) ||
                app.packageName.lowercase().contains(q)
            matchFilter && matchQuery
        }
        appsAdapter?.submitList(filtered)
    }

    private fun startTelemetryPolling() {
        lifecycleScope.launch {
            while (true) {
                val res = runCatching { JSONObject(NativeBridge.nativeGetTelemetry()) }.getOrNull()
                val data = res?.optJSONObject("data")
                val t = data?.optJSONObject("telemetry")
                val running = t?.optBoolean("running", false) ?: AidaVpnService.isRunning

                statusBadge?.text = if (running) "В СЕТИ" else "ОЖИДАНИЕ"
                statusBadge?.setTextColor(if (running) Color.parseColor("#09090B") else c(R.color.text_muted))
                statusBadge?.background = ContextCompat.getDrawable(
                    this@MainActivity,
                    if (running) R.drawable.bg_pill_ok else R.drawable.bg_card
                )
                powerDial?.connected = running

                if (t != null) {
                    speedLabel?.text = "${formatBytes(t.optLong("rx_bps"))}/с"
                    trafficLabel?.text = formatBytes(t.optLong("rx_bytes") + t.optLong("tx_bytes"))
                    uptimeLabel?.text = formatUptime(t.optLong("uptime_secs"))
                }

                if (currentTab == Tab.LOGS) {
                    val logs = data?.optJSONArray("logs") ?: JSONArray()
                    val sb = StringBuilder()
                    for (i in 0 until logs.length()) {
                        val row = logs.optJSONObject(i) ?: continue
                        sb.append('[').append(row.optString("timestamp")).append("] ")
                            .append(row.optString("message")).append('\n')
                    }
                    logsTextView?.text = if (sb.isEmpty()) "Ожидание подключения…" else sb.toString()
                }
                delay(1000)
            }
        }
    }

    private fun activeProfileName(): String? {
        val activeId = appState.optString("active_profile_id")
        val profiles = appState.optJSONArray("profiles") ?: return null
        for (i in 0 until profiles.length()) {
            val p = profiles.optJSONObject(i) ?: continue
            if (p.optString("id") == activeId) return p.optString("name")
        }
        return if (profiles.length() > 0) profiles.optJSONObject(0)?.optString("name") else null
    }

    private fun card(): LinearLayout = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        background = ContextCompat.getDrawable(this@MainActivity, R.drawable.bg_card)
        setPadding(dp(16), dp(14), dp(16), dp(14))
    }

    private fun smallActionBtn(label: String, onClick: () -> Unit): MaterialButton =
        MaterialButton(this).apply {
            text = label
            textSize = 11.5f
            isAllCaps = false
            minHeight = dp(40)
            cornerRadius = dp(10)
            setBackgroundColor(c(R.color.bg_elevated))
            setTextColor(c(R.color.text_primary))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                dp(40)
            ).apply { marginEnd = dp(6) }
            setOnClickListener { onClick() }
        }

    private fun spacer(heightDp: Int): View = View(this).apply {
        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(heightDp))
    }

    private fun copyToClipboard(text: String, okMessage: String) {
        val clip = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        clip.setPrimaryClip(ClipData.newPlainText("AIDA67", text))
        toast(okMessage)
    }

    private fun formatBytes(bytes: Long): String {
        val kb = 1024.0
        val mb = kb * 1024.0
        return when {
            bytes >= mb -> String.format("%.1f МБ", bytes / mb)
            bytes >= kb -> String.format("%.0f КБ", bytes / kb)
            else -> "$bytes Б"
        }
    }

    private fun formatUptime(secs: Long): String {
        val h = secs / 3600
        val m = (secs % 3600) / 60
        val s = secs % 60
        return String.format("%02d:%02d:%02d", h, m, s)
    }

    private fun toast(msg: String) {
        Toast.makeText(this, msg, Toast.LENGTH_LONG).show()
    }

    private fun dp(value: Int): Int = (value * resources.displayMetrics.density).toInt()
    private fun c(colorRes: Int): Int = ContextCompat.getColor(this, colorRes)
}
