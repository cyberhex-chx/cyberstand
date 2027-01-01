package io.github.cyberhex_chx.cyberstand;

import android.Manifest;
import android.app.Activity;
import android.app.PictureInPictureParams;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.util.Rational;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.webkit.JavascriptInterface;
import android.webkit.PermissionRequest;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.util.ArrayList;
import java.util.List;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * A página oficial numa janela própria, que abre os links cyberstand://. As salas, as pessoas e os ajustes são dela;
 * aqui fica só o que uma página não alcança: compartilhar, a janela flutuante e o som com a tela apagada.
 */
public class Principal extends Activity {
    static final String PAGINA = "https://cyberhex-chx.github.io/cyberstand/";
    static final Pattern LINK = Pattern.compile("(?:cyber(?:stand|space)://sala/|cyberhex-chx\\.github\\.io/cyberstand/[^#\\s]*#)([\\w\\-=&%.~:,/+]+)");

    FrameLayout raiz;
    WebView pagina;
    View cheia;
    WebChromeClient.CustomViewCallback aoSair;
    PermissionRequest pedido;
    ValueCallback<Uri[]> foto;
    /** O que a página contou por último; veja `Ponte`. */
    boolean assiste, flutua, fundo, parada;
    Rational forma = new Rational(16, 9);
    /** Para o "Sair" da notificação, que chega pelo serviço. */
    static Principal aberta;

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
        aberta = this;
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
        // A página que já está aberta troca de sala sozinha, e se despede da outra.
        if (pagina != null) pagina.loadUrl(endereco(sala)); else mostrar(endereco(sala));
    }

    static String endereco(String sala) { return sala == null ? PAGINA : PAGINA + "#" + sala; }

    void trocar(View v) {
        sairDaCheia();
        if (pagina != null) pagina.destroy();
        pagina = null;
        foto = null;
        pedido = null;
        contou(false, false, false, false, "", forma);
        raiz.removeAllViews();
        raiz.addView(v);
    }

    void semConexao(String url) {
        LinearLayout c = new LinearLayout(this);
        c.setOrientation(LinearLayout.VERTICAL);
        c.setGravity(Gravity.CENTER);
        int m = Math.round(28 * getResources().getDisplayMetrics().density);
        c.setPadding(m, m, m, m);
        TextView t = new TextView(this);
        t.setText("Sem conexão com a internet");
        t.setTextSize(20);
        t.setGravity(Gravity.CENTER);
        t.setPadding(0, 0, 0, m);
        Button b = new Button(this);
        b.setText("Tentar de novo");
        b.setAllCaps(false);
        b.setTextColor(0xffffffff);
        b.setBackgroundTintList(android.content.res.ColorStateList.valueOf(0xff702090));
        b.setOnClickListener(v -> mostrar(url));
        c.addView(t);
        c.addView(b, new LinearLayout.LayoutParams(-1, -2));
        trocar(c);
    }

    String versao() {
        try { return getPackageManager().getPackageInfo(getPackageName(), 0).versionName; } catch (PackageManager.NameNotFoundException e) { return "0"; }
    }

    void mostrar(String url) {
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
        // A página usa isto para mostrar as telas do app, e a versão para avisar quando sai outra.
        s.setUserAgentString(s.getUserAgentString() + " cyberstand-android/" + versao());
        w.addJavascriptInterface(new Ponte(), "cyberspace");
        w.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest r) {
                if (r.getUrl().toString().startsWith(PAGINA)) return false;
                try {
                    if ("https".equals(r.getUrl().getScheme())) startActivity(new Intent(Intent.ACTION_VIEW, r.getUrl()).addFlags(Intent.FLAG_ACTIVITY_NO_USER_ACTION));
                } catch (ActivityNotFoundException e) { /* sem navegador, fica como está */ }
                return true;
            }

            @Override
            public void onReceivedError(WebView v, WebResourceRequest r, WebResourceError e) {
                if (v == pagina && r.isForMainFrame()) semConexao(r.getUrl().toString());
            }

            /** Sem memória, o Android fecha a página; sem isto, o app fecharia junto. */
            @Override
            public boolean onRenderProcessGone(WebView v, RenderProcessGoneDetail d) {
                if (v == pagina) mostrar(v.getUrl() == null ? PAGINA : v.getUrl());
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
                Intent i = new Intent(Intent.ACTION_GET_CONTENT).addCategory(Intent.CATEGORY_OPENABLE).setType("image/*").addFlags(Intent.FLAG_ACTIVITY_NO_USER_ACTION);
                try { startActivityForResult(i, 2); } catch (ActivityNotFoundException e) { escolhida(null); }
                return true;
            }

            @Override
            public void onHideCustomView() { sairDaCheia(); }
        });
        w.loadUrl(url);
    }

    /** O que a página pode pedir ao Android. As chamadas chegam por outra linha de execução. */
    public class Ponte {
        @JavascriptInterface
        public void compartilhar(String texto) {
            if (texto == null || texto.length() > 4000) return;
            Intent i = new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, texto);
            // Sair para compartilhar não é deixar o app: sem isto, abriria a janela flutuante.
            runOnUiThread(() -> startActivity(Intent.createChooser(i, null).addFlags(Intent.FLAG_ACTIVITY_NO_USER_ACTION)));
        }

        @JavascriptInterface
        public void estado(String json) {
            try {
                JSONObject o = new JSONObject(json);
                int l = o.optInt("l"), a = o.optInt("a");
                String sala = o.optString("sala");
                // O Android recusa janelas mais compridas que isto.
                Rational f = l < 1 || a < 1 ? new Rational(16, 9) : l > 2.3 * a ? new Rational(23, 10) : a > 2.3 * l ? new Rational(10, 23) : new Rational(l, a);
                boolean ve = o.optBoolean("assiste"), camera = o.optBoolean("camera"), flutua = o.optBoolean("flutua"), fundo = o.optBoolean("fundo");
                runOnUiThread(() -> { if (pagina != null) contou(ve, camera, flutua, fundo, sala.length() > 60 ? sala.substring(0, 60) : sala, f); });
            } catch (JSONException e) { /* a página nunca manda outra coisa */ }
        }
    }

    void contou(boolean ve, boolean camera, boolean flutua, boolean fundo, String sala, Rational forma) {
        assiste = ve;
        this.flutua = flutua;
        this.fundo = fundo;
        this.forma = forma;
        if (ve || camera) getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        if (podeFlutuar()) setPictureInPictureParams(janela());
        Intent i = new Intent(this, Servico.class).putExtra("sala", sala);
        if (!ve || !fundo) { stopService(i); return; }
        // Só começa com o app na tela; depois, é ele que mantém o app vivo.
        try { startService(i); } catch (IllegalStateException e) { return; }
        if (Build.VERSION.SDK_INT >= 33 && !parada && pedido == null && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
            && !getPreferences(MODE_PRIVATE).getBoolean("pediu", false)) {
            getPreferences(MODE_PRIVATE).edit().putBoolean("pediu", true).apply();
            requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, 3);
        }
    }

    boolean podeFlutuar() { return getPackageManager().hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE); }

    PictureInPictureParams janela() {
        PictureInPictureParams.Builder b = new PictureInPictureParams.Builder().setAspectRatio(forma);
        if (Build.VERSION.SDK_INT >= 31) b.setAutoEnterEnabled(assiste && flutua).setSeamlessResizeEnabled(true);
        return b.build();
    }

    /** Até o Android 11 é o app que abre a janela; depois, `setAutoEnterEnabled`. */
    @Override
    protected void onUserLeaveHint() {
        super.onUserLeaveHint();
        if (Build.VERSION.SDK_INT < 31 && assiste && flutua && podeFlutuar()) enterPictureInPictureMode(janela());
    }

    @Override
    public void onPictureInPictureModeChanged(boolean dentro, Configuration c) {
        super.onPictureInPictureModeChanged(dentro, c);
        pedir("flutuar(" + dentro + ")");
        // Fechada no X, e não ampliada de volta: a pessoa não quer mais ver nem ouvir.
        if (!dentro && parada) pedir("pararTudo()");
    }

    /**
     * O "Sair" da notificação. Sem sala não há o que ver na janela flutuante, e ela se fecha. Aberta, o Android às
     * vezes desenhava o app reaberto espremido no lugar dela, com o resto da tela preto e sem receber toques.
     */
    void sair() {
        pedir("sairDaSala()");
        if (isInPictureInPictureMode()) moveTaskToBack(true);
    }

    void pedir(String js) { if (pagina != null) pagina.evaluateJavascript(js, null); }

    @Override
    protected void onStart() { super.onStart(); parada = false; }

    @Override
    protected void onStop() { super.onStop(); parada = true; }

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
    public void onRequestPermissionsResult(int codigo, String[] quais, int[] respostas) { if (codigo == 1) responder(); }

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
        // A página fecha o menu, a janela ou a sala; sem nada disso aberto, sai do app.
        else if (pagina != null) pagina.evaluateJavascript("typeof voltar === 'function' && voltar()", r -> { if (!"true".equals(r)) super.onBackPressed(); });
        else super.onBackPressed();
    }

    @Override
    protected void onDestroy() {
        stopService(new Intent(this, Servico.class));
        if (aberta == this) aberta = null;
        if (pagina != null) pagina.destroy();
        super.onDestroy();
    }
}
