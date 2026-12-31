package io.github.cyberhex_chx.cyberstand;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.IBinder;
import android.os.PowerManager;

/** Existe só enquanto se assiste: é o que deixa o som continuar com a tela apagada. */
public class Servico extends Service {
    static final String SAIR = "sair", CANAL = "assistindo";
    PowerManager.WakeLock acordado;

    @Override
    public void onCreate() {
        NotificationChannel c = new NotificationChannel(CANAL, "Assistindo", NotificationManager.IMPORTANCE_LOW);
        c.setShowBadge(false);
        getSystemService(NotificationManager.class).createNotificationChannel(c);
        // Sem isto o processador dorme com a tela, e a conexão cai.
        acordado = getSystemService(PowerManager.class).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "cyberspace:assistindo");
        acordado.acquire();
    }

    @Override
    public int onStartCommand(Intent i, int f, int id) {
        if (SAIR.equals(i.getAction())) {
            if (Principal.aberta != null) Principal.aberta.pedir("sairDaSala()");
            stopSelf();
            return START_NOT_STICKY;
        }
        String sala = i.getStringExtra("sala");
        PendingIntent abrir = PendingIntent.getActivity(this, 0, new Intent(this, Principal.class), PendingIntent.FLAG_IMMUTABLE);
        PendingIntent sair = PendingIntent.getService(this, 1, new Intent(this, Servico.class).setAction(SAIR), PendingIntent.FLAG_IMMUTABLE);
        startForeground(1, new Notification.Builder(this, CANAL).setSmallIcon(R.drawable.aviso)
            .setContentTitle(sala == null || sala.isEmpty() ? "Assistindo" : "Assistindo em " + sala).setContentText("Toque para voltar")
            .setContentIntent(abrir).setOngoing(true).setCategory(Notification.CATEGORY_SERVICE)
            .addAction(new Notification.Action.Builder(null, "Sair", sair).build()).build(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
        return START_NOT_STICKY;
    }

    @Override
    public void onDestroy() { acordado.release(); }

    @Override
    public IBinder onBind(Intent i) { return null; }
}
