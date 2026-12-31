package org.mozilla.firefoxsend

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.webkit.*
import android.widget.EditText
import org.json.JSONObject

/** The Rust/WASM application runs on the user's own HTTPS origin. */
class MainActivity : Activity() {
    private lateinit var web: WebView
    private var chooser: ValueCallback<Array<Uri>>? = null
    private val prefs by lazy { getSharedPreferences("send", MODE_PRIVATE) }
    private var origin = ""

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        setContentView(R.layout.activity_main)
        web = findViewById(R.id.webView)
        web.setOnApplyWindowInsetsListener { view, insets ->
            view.setPadding(0, insets.systemWindowInsetTop, 0, insets.systemWindowInsetBottom)
            insets
        }
        web.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            allowFileAccess = false
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
        }
        web.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) =
                !request.url.toString().startsWith("$origin/")
            override fun onPageFinished(view: WebView, url: String) {
                if (url != "$origin/" || intent.action != Intent.ACTION_SEND) return
                val text = intent.getStringExtra(Intent.EXTRA_TEXT) ?: return
                intent.removeExtra(Intent.EXTRA_TEXT)
                view.evaluateJavascript("""
                    const data = new DataTransfer();
                    data.items.add(new File([${JSONObject.quote(text)}], "shared.txt", {type:"text/plain"}));
                    const input = document.getElementById("files");
                    input.files = data.files;
                    input.dispatchEvent(new Event("change"));
                """.trimIndent(), null)
            }
        }
        web.webChromeClient = object : WebChromeClient() {
            override fun onShowFileChooser(view: WebView, callback: ValueCallback<Array<Uri>>, params: FileChooserParams): Boolean {
                if (view.url != "$origin/") return false
                val uri = intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)
                if (intent.action == Intent.ACTION_SEND && uri?.scheme == "content") {
                    intent.removeExtra(Intent.EXTRA_STREAM)
                    callback.onReceiveValue(arrayOf(uri))
                } else {
                    chooser?.onReceiveValue(null)
                    chooser = callback
                    startActivityForResult(params.createIntent(), 1)
                }
                return true
            }
        }
        origin = prefs.getString("origin", "") ?: ""
        if (origin.isEmpty()) chooseServer() else web.loadUrl("$origin/")
    }

    private fun chooseServer() {
        val input = EditText(this).apply { hint = "https://send.example.org" }
        AlertDialog.Builder(this).setTitle("Send • HTTPS").setView(input)
            .setPositiveButton(android.R.string.ok) { _, _ ->
                val uri = Uri.parse(input.text.toString().trim().trimEnd('/'))
                if (uri.scheme != "https" || uri.host.isNullOrBlank() || uri.userInfo != null ||
                    !uri.path.isNullOrEmpty() || uri.query != null || uri.fragment != null) {
                    chooseServer()
                } else {
                    origin = uri.toString()
                    prefs.edit().putString("origin", origin).apply()
                    web.loadUrl("$origin/")
                }
            }.setOnCancelListener { finish() }.show()
    }

    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        super.onActivityResult(request, result, data)
        if (request == 1) {
            chooser?.onReceiveValue(WebChromeClient.FileChooserParams.parseResult(result, data))
            chooser = null
        }
    }
}
