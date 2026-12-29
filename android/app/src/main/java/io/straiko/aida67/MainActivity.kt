package io.straiko.aida67

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.VpnService
import android.os.Bundle
import android.text.Editable
import android.text.TextWatcher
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
 * Single-activity dark AIDA67 SensorPanel UI with four tabs:
 * Старт (HUD + 1-tap Share), Серверы, Обход (Gosuslugi/banks + app picker), and Логи.
 */
class MainActivity : AppCompatActivity() {

    private enum class Tab { DASHBOARD, SERVERS, BYPASS, LOGS }

    private var currentTab: Tab = Tab.DASHBOARD
    private var appState: JSONObject = JSONObject()
    private var installedApps: List<InstalledAppItem> = emptyList()
    private var appsFilter: String = "all" // all | excluded | ru
    private var appSearchQuery: String = ""

    private lateinit var contentHost: LinearLayout
    private var connectBtn: MaterialButton? = null
    private var statusLabel: TextView? = null
    private var speedLabel: TextView? = null
    private var uptimeLabel: TextView? = null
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
        if (uri.startsWith("aida67://")) {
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

        // Top SensorPanel header
        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundColor(c(R.color.bg_card))
            setPadding(dp(16), dp(14), dp(16), dp(12))
        }
        val logo = ImageView(this).apply {
            setImageResource(R.mipmap.ic_launcher)
            layoutParams = LinearLayout.LayoutParams(dp(32), dp(32)).apply {
                marginEnd = dp(10)
            }
        }
        val wordmark = TextView(this).apply {
            textSize = 20f
            setTypeface(null, android.graphics.Typeface.BOLD)
            text = android.text.SpannableString("AIDA67").apply {
                setSpan(android.text.style.ForegroundColorSpan(c(R.color.text_primary)), 0, 4, 0)
                setSpan(android.text.style.ForegroundColorSpan(c(R.color.accent_six)), 4, 5, 0)
                setSpan(android.text.style.ForegroundColorSpan(c(R.color.accent_seven)), 5, 6, 0)
            }
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        statusLabel = TextView(this).apply {
            text = "STANDBY"
            textSize = 11f
            setTextColor(c(R.color.text_muted))
            typeface = android.graphics.Typeface.MONOSPACE
        }
        header.addView(logo)
        header.addView(wordmark)
        header.addView(statusLabel)
        root.addView(header)

        // Scrollable tab content host
        contentHost = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(16), dp(16), dp(16))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                0,
                1f
            )
        }
        root.addView(contentHost)

        // Bottom nav bar
        val navBar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setBackgroundColor(c(R.color.bg_card))
            setPadding(dp(8), dp(8), dp(8), dp(12))
        }
        val tabs = listOf(
            Tab.DASHBOARD to "Старт",
            Tab.SERVERS to "Серверы",
            Tab.BYPASS to "Обход РФ",
            Tab.LOGS to "Логи"
        )
        tabs.forEach { (tab, label) ->
            val btn = MaterialButton(this, null, com.google.android.material.R.attr.borderlessButtonStyle).apply {
                text = label
                textSize = 12f
                isAllCaps = false
                setTextColor(c(R.color.text_primary))
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
                setOnClickListener { renderTab(tab) }
            }
            navBar.addView(btn)
        }
        root.addView(navBar)

        setContentView(root)
    }

    private fun renderTab(tab: Tab) {
        currentTab = tab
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

        val heroCard = card().apply {
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(dp(20), dp(24), dp(20), dp(24))
        }

        val balance = TextView(this).apply {
            text = "6 VPN  ━━━━ ● ━━━━  7 ОБХОД РФ"
            textSize = 12f
            typeface = android.graphics.Typeface.MONOSPACE
            setTextColor(c(R.color.accent_cyan))
            gravity = Gravity.CENTER
            setPadding(0, 0, 0, dp(18))
        }
        heroCard.addView(balance)

        connectBtn = MaterialButton(this).apply {
            text = if (AidaVpnService.isRunning) getString(R.string.disconnect_label) else getString(R.string.connect_label)
            textSize = 16f
            setBackgroundColor(c(if (AidaVpnService.isRunning) R.color.accent_six else R.color.accent_cyan))
            setTextColor(c(if (AidaVpnService.isRunning) R.color.text_primary else R.color.bg_root))
            cornerRadius = dp(16)
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                dp(58)
            )
            setOnClickListener { toggleVpn() }
        }
        heroCard.addView(connectBtn)

        val activeName = activeProfileName()
        val serverTxt = TextView(this).apply {
            text = activeName ?: "Добавьте подписку во вкладке «Серверы»"
            textSize = 14f
            setTextColor(c(R.color.text_muted))
            gravity = Gravity.CENTER
            setPadding(0, dp(14), 0, dp(14))
        }
        heroCard.addView(serverTxt)

        val shareBtn = MaterialButton(this).apply {
            text = getString(R.string.share_label)
            isAllCaps = false
            setBackgroundColor(c(R.color.bg_elevated))
            setTextColor(c(R.color.accent_cyan))
            strokeWidth = dp(1)
            strokeColor = android.content.res.ColorStateList.valueOf(c(R.color.accent_cyan))
            cornerRadius = dp(12)
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                dp(48)
            )
            setOnClickListener { shareSubscription("") }
        }
        heroCard.addView(shareBtn)
        col.addView(heroCard)

        col.addView(spacer(12))

        val metricsRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        val speedCard = card().apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginEnd = dp(6)
            }
        }
        speedCard.addView(labelSmall("СКОРОСТЬ ↓ / ↑"))
        speedLabel = TextView(this).apply {
            text = "0 Б/с"
            textSize = 15f
            typeface = android.graphics.Typeface.MONOSPACE
            setTextColor(c(R.color.accent_cyan))
        }
        speedCard.addView(speedLabel)

        val upCard = card().apply {
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginStart = dp(6)
            }
        }
        upCard.addView(labelSmall("АПТАЙМ"))
        uptimeLabel = TextView(this).apply {
            text = "00:00:00"
            textSize = 15f
            typeface = android.graphics.Typeface.MONOSPACE
            setTextColor(c(R.color.status_ok))
        }
        upCard.addView(uptimeLabel)

        metricsRow.addView(speedCard)
        metricsRow.addView(upCard)
        col.addView(metricsRow)

        col.addView(spacer(12))

        val ruCard = card()
        val smartRuOn = appState.optJSONObject("bypass_config")?.optBoolean("smart_ru_enabled", true) ?: true
        val excludedCount = appState.optJSONObject("bypass_config")?.optJSONArray("excluded_apps")?.length() ?: 0
        ruCard.addView(TextView(this).apply {
            text = if (smartRuOn) "Госуслуги и банки РФ: НАПРЯМУЮ ($excludedCount прил.)" else "Автообход РФ выключен"
            textSize = 14f
            setTextColor(c(if (smartRuOn) R.color.accent_seven else R.color.text_muted))
            setTypeface(null, android.graphics.Typeface.BOLD)
        })
        ruCard.addView(TextView(this).apply {
            text = "Нажмите, чтобы быстро выбрать приложения, в которых VPN не работает"
            textSize = 12f
            setTextColor(c(R.color.text_muted))
            setPadding(0, dp(4), 0, 0)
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
            textSize = 15f
            setTextColor(c(R.color.text_primary))
            setTypeface(null, android.graphics.Typeface.BOLD)
        })
        val input = EditText(this).apply {
            hint = "https://... или aida67://... или vless://..."
            setHintTextColor(c(R.color.text_muted))
            setTextColor(c(R.color.text_primary))
            textSize = 13f
            setSingleLine(true)
        }
        addCard.addView(input)

        val btnRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        val pasteBtn = MaterialButton(this).apply {
            text = "Из буфера"
            isAllCaps = false
            setBackgroundColor(c(R.color.bg_elevated))
            setTextColor(c(R.color.text_primary))
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginEnd = dp(6)
            }
            setOnClickListener {
                val clip = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                val text = clip.primaryClip?.getItemAt(0)?.coerceToText(this@MainActivity)?.toString()
                if (!text.isNullOrBlank()) input.setText(text)
            }
        }
        val addBtn = MaterialButton(this).apply {
            text = "Добавить"
            isAllCaps = false
            setBackgroundColor(c(R.color.accent_cyan))
            setTextColor(c(R.color.bg_root))
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginStart = dp(6)
            }
            setOnClickListener {
                val raw = input.text.toString().trim()
                if (raw.isNotEmpty()) {
                    input.setText("")
                    importRaw(raw)
                }
            }
        }
        btnRow.addView(pasteBtn)
        btnRow.addView(addBtn)
        addCard.addView(btnRow)

        val pingRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        val pingBtn = MaterialButton(this).apply {
            text = "Пинг всех"
            isAllCaps = false
            setBackgroundColor(c(R.color.bg_elevated))
            setTextColor(c(R.color.text_primary))
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginEnd = dp(6)
            }
            setOnClickListener {
                lifecycleScope.launch {
                    val res = withContext(Dispatchers.IO) { JSONObject(NativeBridge.nativePingAll()) }
                    if (res.optBoolean("ok", false)) {
                        val d = res.optJSONObject("data")
                        appState = d?.optJSONObject("state") ?: appState
                        toast("Доступно серверов: ${d?.optInt("reachable", 0)}")
                        if (currentTab == Tab.SERVERS) renderTab(Tab.SERVERS)
                    }
                }
            }
        }
        val fastestBtn = MaterialButton(this).apply {
            text = "Самый быстрый"
            isAllCaps = false
            setBackgroundColor(c(R.color.bg_elevated))
            setTextColor(c(R.color.accent_seven))
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginStart = dp(6)
            }
            setOnClickListener {
                val res = JSONObject(NativeBridge.nativePickFastest())
                if (res.optBoolean("ok", false)) {
                    appState = res.optJSONObject("data") ?: appState
                    toast("Выбран сервер с минимальным пингом")
                    renderTab(Tab.SERVERS)
                } else {
                    toast(res.optString("error", "Сначала сделайте пинг"))
                }
            }
        }
        pingRow.addView(pingBtn)
        pingRow.addView(fastestBtn)
        addCard.addView(pingRow)
        col.addView(addCard)

        val subs = appState.optJSONArray("subscriptions") ?: JSONArray()
        for (i in 0 until subs.length()) {
            val sub = subs.optJSONObject(i) ?: continue
            val subId = sub.optString("id")
            col.addView(spacer(8))
            val sc = card()
            sc.addView(TextView(this).apply {
                text = "${sub.optString("title")} (${sub.optJSONArray("profile_ids")?.length() ?: 0})"
                textSize = 14f
                setTextColor(c(R.color.text_primary))
                setTypeface(null, android.graphics.Typeface.BOLD)
            })
            val row = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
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

        val activeId = appState.optString("active_profile_id")
        val profiles = appState.optJSONArray("profiles") ?: JSONArray()
        for (i in 0 until profiles.length()) {
            val p = profiles.optJSONObject(i) ?: continue
            val pid = p.optString("id")
            val isActive = pid == activeId
            col.addView(spacer(8))
            val pc = card().apply {
                if (isActive) setBackgroundColor(c(R.color.bg_elevated))
            }
            val ping = if (p.has("last_ping_ms") && !p.isNull("last_ping_ms")) "${p.optInt("last_ping_ms")} ms" else "—"
            pc.addView(TextView(this).apply {
                text = (if (isActive) "● " else "") + "${p.optString("name")}  •  $ping"
                textSize = 14f
                setTextColor(c(if (isActive) R.color.accent_cyan else R.color.text_primary))
                setTypeface(null, android.graphics.Typeface.BOLD)
            })
            pc.addView(TextView(this).apply {
                text = "${p.optString("protocol").uppercase()} / ${p.optString("security").uppercase()} — ${p.optString("host")}:${p.optInt("port")}"
                textSize = 11f
                typeface = android.graphics.Typeface.MONOSPACE
                setTextColor(c(R.color.text_muted))
            })
            pc.setOnClickListener {
                val res = JSONObject(NativeBridge.nativeSelectProfile(pid))
                if (res.optBoolean("ok", false)) {
                    appState = res.optJSONObject("data") ?: appState
                    toast("Выбран сервер: ${p.optString("name")}")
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
        val masterTxt = TextView(this).apply {
            text = "Автообход Госуслуг и банков РФ"
            textSize = 15f
            setTypeface(null, android.graphics.Typeface.BOLD)
            setTextColor(c(R.color.accent_seven))
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        val masterSwitch = MaterialSwitch(this).apply {
            isChecked = bypass.optBoolean("smart_ru_enabled", true)
            setOnCheckedChangeListener { _, isChecked ->
                val res = JSONObject(NativeBridge.nativeSetSmartRuBypass(isChecked))
                if (res.optBoolean("ok", false)) {
                    appState = res.optJSONObject("data") ?: appState
                }
            }
        }
        masterRow.addView(masterTxt)
        masterRow.addView(masterSwitch)
        masterCard.addView(masterRow)

        val enabledCats = mutableSetOf<String>()
        val catArr = bypass.optJSONArray("enabled_categories") ?: JSONArray()
        for (i in 0 until catArr.length()) enabledCats.add(catArr.optString(i))

        val chipScroll = HorizontalScrollView(this).apply { isHorizontalScrollBarEnabled = false }
        val chipGroup = ChipGroup(this).apply { isSingleSelection = false }
        RuPresets.categories.forEach { cat ->
            val chip = Chip(this).apply {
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
            }
            chipGroup.addView(chip)
        }
        chipScroll.addView(chipGroup)
        masterCard.addView(chipScroll)
        contentHost.addView(masterCard)

        contentHost.addView(spacer(10))

        // Search + quick filter chips
        val search = EditText(this).apply {
            hint = "Поиск приложения (например: Сбер, Госуслуги)…"
            setHintTextColor(c(R.color.text_muted))
            setTextColor(c(R.color.text_primary))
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
        }
        contentHost.addView(search)

        val filterGroup = ChipGroup(this).apply { isSingleSelection = true }
        listOf("all" to "Все", "excluded" to "Без VPN", "ru" to "РФ-сервисы").forEach { (id, title) ->
            val chip = Chip(this).apply {
                text = title
                isCheckable = true
                isChecked = appsFilter == id
                setOnClickListener {
                    appsFilter = id
                    filterAndShowApps()
                }
            }
            filterGroup.addView(chip)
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
        appsAdapter = AppsAdapter(emptyList()) { _, _ ->
            persistExcludedApps()
        }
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
        val topRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        topRow.addView(TextView(this).apply {
            text = "Журнал движка Rust"
            textSize = 15f
            setTextColor(c(R.color.text_primary))
            setTypeface(null, android.graphics.Typeface.BOLD)
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        })
        topRow.addView(smallActionBtn("Копировать") {
            val txt = logsTextView?.text?.toString().orEmpty()
            copyToClipboard(txt, "Логи скопированы")
        })
        logCard.addView(topRow)

        val scroll = ScrollView(this).apply {
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                0,
                1f
            )
        }
        logsTextView = TextView(this).apply {
            text = "Загрузка…"
            textSize = 11f
            typeface = android.graphics.Typeface.MONOSPACE
            setTextColor(c(R.color.text_muted))
        }
        scroll.addView(logsTextView)
        logCard.addView(scroll)
        contentHost.addView(logCard)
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

                statusLabel?.text = if (running) "ONLINE" else "STANDBY"
                statusLabel?.setTextColor(c(if (running) R.color.status_ok else R.color.text_muted))

                connectBtn?.text = if (running) getString(R.string.disconnect_label) else getString(R.string.connect_label)
                connectBtn?.setBackgroundColor(c(if (running) R.color.accent_six else R.color.accent_cyan))
                connectBtn?.setTextColor(c(if (running) R.color.text_primary else R.color.bg_root))

                if (t != null) {
                    speedLabel?.text = "${formatBytes(t.optLong("rx_bps"))}/с ↓  ${formatBytes(t.optLong("tx_bps"))}/с ↑"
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
                    logsTextView?.text = if (sb.isEmpty()) "Логов пока нет" else sb.toString()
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
        setPadding(dp(14), dp(14), dp(14), dp(14))
    }

    private fun labelSmall(text: String): TextView = TextView(this).apply {
        this.text = text
        textSize = 10f
        setTextColor(c(R.color.text_muted))
    }

    private fun smallActionBtn(label: String, onClick: () -> Unit): MaterialButton =
        MaterialButton(this).apply {
            text = label
            textSize = 11f
            isAllCaps = false
            setBackgroundColor(c(R.color.bg_elevated))
            setTextColor(c(R.color.text_primary))
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply {
                marginEnd = dp(6)
            }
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
        Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
    }

    private fun dp(value: Int): Int = (value * resources.displayMetrics.density).toInt()
    private fun c(colorRes: Int): Int = ContextCompat.getColor(this, colorRes)
}
