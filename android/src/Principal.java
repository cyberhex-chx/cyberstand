package io.github.cyberhex_chx.cyberstand;

import android.Manifest;
import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.webkit.PermissionRequest;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.util.ArrayList;
import java.util.List;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** Assiste a uma sala e transmite a câmera: a página oficial numa janela própria, que abre os links cyberstand://. */
public class Principal extends Activity {
    static final String PAGINA = "https://cyberhex-chx.github.io/cyberstand/";
    static final Pattern LINK = Pattern.compile("(?:cyber(?:stand|space)://sala/|cyberhex-chx\\.github\\.io/cyberstand/[^#\\s]*#)([\\w\\-=&%.~:,/+]+)");

    FrameLayout raiz;
    WebView pagina;
    View cheia;
    WebChromeClient.CustomViewCallback aoSair;
    PermissionRequest pedido;
    ValueCallback<Uri[]> foto;

    @Override
    protected void onCreate(Bundle b) {
        super.onCreate(b);
        raiz = new FrameLayout(this);
        raiz.setBackgroundColor(getColor(R.color.fundo));
        raiz.setOnApplyWindowInsetsListener((v, i) -> {
            // Em tela cheia o vídeo passa por baixo do recorte da câmera.
            android.graphics.Insets m = cheia != null ? android.graphics.Insets.NONE
                : i.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
            v.setPadding(m.left, m.top, m.right, m.bottom);
            return WindowInsets.CONSUMED;
        });
        setContentView(raiz);
        abrir(getIntent());
    }

    @Override
    protected void onNewIntent(Intent i) {
        super.onNewIntent(i);
        setIntent(i);
        if (sala(i) != null) abrir(i);
    }

    static String sala(Intent i) {
        return sala(Intent.ACTION_SEND.equals(i.getAction()) ? i.getStringExtra(Intent.EXTRA_TEXT) : i.getDataString());
    }

    static String sala(String texto) {
        Matcher m = LINK.matcher(texto == null ? "" : texto);
        return m.find() ? m.group(1) : null;
    }

    void abrir(Intent i) {
        String sala = sala(i);
        if (sala == null) pedirLink(); else assistir(sala);
    }

    void trocar(View v) {
        sairDaCheia();
        if (pagina != null) pagina.destroy();
        pagina = null;
        foto = null;
        pedido = null;
        raiz.removeAllViews();
        raiz.addView(v);
    }

    void pedirLink() {
        LinearLayout c = new LinearLayout(this);
        c.setOrientation(LinearLayout.VERTICAL);
        c.setGravity(Gravity.CENTER);
        int m = Math.round(28 * getResources().getDisplayMetrics().density);
        c.setPadding(m, m, m, m);
        TextView t = new TextView(this);
        t.setText("Cole o link da sala que seu amigo mandou");
        t.setTextSize(20);
        t.setGravity(Gravity.CENTER);
        EditText e = new EditText(this);
        e.setSingleLine();
        e.setHint("Link da sala");
        Button b = new Button(this);
        b.setText("Assistir");
        b.setAllCaps(false);
        b.setTextColor(0xffffffff);
        b.setBackgroundTintList(android.content.res.ColorStateList.valueOf(0xff702090));
        b.setOnClickListener(v -> {
            String sala = sala(e.getText().toString());
            if (sala == null) e.setError("Este não é um link do cyberspace."); else assistir(sala);
        });
        c.addView(t);
        c.addView(e, new LinearLayout.LayoutParams(-1, -2));
        c.addView(b, new LinearLayout.LayoutParams(-1, -2));
        trocar(c);
        getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
    }

    void assistir(String sala) {
        WebView w = new WebView(this);
        trocar(w);
        pagina = w;
        w.setBackgroundColor(getColor(R.color.fundo));
        WebSettings s = w.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setMediaPlaybackRequiresUserGesture(false);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        // A página usa isto para não oferecer "Abrir no app" dentro do app.
        s.setUserAgentString(s.getUserAgentString() + " cyberstand-android");
        w.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest r) {
                if (r.getUrl().toString().startsWith(PAGINA)) return false;
                try {
                    if ("https".equals(r.getUrl().getScheme())) startActivity(new Intent(Intent.ACTION_VIEW, r.getUrl()));
                } catch (ActivityNotFoundException e) { /* sem navegador, fica como está */ }
                return true;
            }
        });
        w.setWebChromeClient(new WebChromeClient() {
            @Override
            public void onShowCustomView(View v, CustomViewCallback c) {
                sairDaCheia();
                cheia = v;
                aoSair = c;
                v.setBackgroundColor(0xff000000);
                raiz.addView(v, new FrameLayout.LayoutParams(-1, -1));
                barras(false);
            }

            @Override
            public void onPermissionRequest(PermissionRequest p) { runOnUiThread(() -> liberar(p)); }

            @Override
            public void onPermissionRequestCanceled(PermissionRequest p) { if (pedido == p) pedido = null; }

            @Override
            @SuppressWarnings("deprecation")
            public boolean onShowFileChooser(WebView v, ValueCallback<Uri[]> c, FileChooserParams p) {
                escolhida(null);
                foto = c;
                // Só o arquivo escolhido chega à página; não pede acesso às fotos.
                Intent i = new Intent(Intent.ACTION_GET_CONTENT).addCategory(Intent.CATEGORY_OPENABLE).setType("image/*");
                try { startActivityForResult(i, 2); } catch (ActivityNotFoundException e) { escolhida(null); }
                return true;
            }

            @Override
            public void onHideCustomView() { sairDaCheia(); }
        });
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        w.loadUrl(PAGINA + "#" + sala);
    }

    @Override
    @SuppressWarnings("deprecation")
    protected void onActivityResult(int codigo, int resultado, Intent i) {
        if (codigo == 2) escolhida(resultado == RESULT_OK && i != null ? i.getData() : null);
    }

    /** Sem resposta, a página nunca mais abriria o seletor. */
    void escolhida(Uri u) {
        if (foto != null) foto.onReceiveValue(u == null ? null : new Uri[] {u});
        foto = null;
    }

    /** A página pede a câmera ou o microfone; quem decide é a pessoa, na janela do Android. */
    void liberar(PermissionRequest p) {
        Uri nossa = Uri.parse(PAGINA), dela = p.getOrigin();
        if (pedido != null || !nossa.getScheme().equals(dela.getScheme()) || !nossa.getHost().equals(dela.getHost())) {
            p.deny();
            return;
        }
        pedido = p;
        List<String> faltam = new ArrayList<>();
        for (String r : p.getResources()) {
            String a = doAndroid(r);
            if (a != null && checkSelfPermission(a) != PackageManager.PERMISSION_GRANTED) faltam.add(a);
        }
        if (faltam.isEmpty()) responder(); else requestPermissions(faltam.toArray(new String[0]), 1);
    }

    static String doAndroid(String recurso) {
        if (PermissionRequest.RESOURCE_VIDEO_CAPTURE.equals(recurso)) return Manifest.permission.CAMERA;
        if (PermissionRequest.RESOURCE_AUDIO_CAPTURE.equals(recurso)) return Manifest.permission.RECORD_AUDIO;
        return null;
    }

    void responder() {
        PermissionRequest p = pedido;
        pedido = null;
        if (p == null) return;
        List<String> pode = new ArrayList<>();
        for (String r : p.getResources()) {
            String a = doAndroid(r);
            if (a != null && checkSelfPermission(a) == PackageManager.PERMISSION_GRANTED) pode.add(r);
        }
        if (pode.isEmpty()) p.deny(); else p.grant(pode.toArray(new String[0]));
    }

    @Override
    public void onRequestPermissionsResult(int codigo, String[] quais, int[] respostas) { responder(); }

    void sairDaCheia() {
        if (cheia == null) return;
        raiz.removeView(cheia);
        cheia = null;
        aoSair.onCustomViewHidden();
        barras(true);
    }

    void barras(boolean mostrar) {
        WindowInsetsController c = getWindow().getInsetsController();
        c.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
        if (mostrar) c.show(WindowInsets.Type.systemBars()); else c.hide(WindowInsets.Type.systemBars());
        setRequestedOrientation(mostrar ? ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED : ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE);
        raiz.requestApplyInsets();
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        if (cheia != null) sairDaCheia();
        else if (pagina != null) pedirLink();
        else super.onBackPressed();
    }

    @Override
    protected void onDestroy() {
        if (pagina != null) pagina.destroy();
        super.onDestroy();
    }
}
