package hoteldusk;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;

/**
 * The first page of the app: asks for the player's ROM and starts the game. Also
 * takes patches and saved games in and out, since nobody can look into the folder
 * of an app. Source: developer.android.com, "Access documents and other files from
 * shared storage".
 */
public class Start extends Activity {
    private static final int ROM = 1, PATCH = 2, SAVE_IN = 3, SAVE_OUT = 4;

    private File rom, save, error;
    private LinearLayout page;
    /** The game was started, and is in front of this page; a file is being copied. */
    private boolean plays, isBehind, works;

    /** English, unless the player chose Turkish in the menu of the game. */
    private boolean turkish;

    private String say(String turkish, String english) {
        return this.turkish ? turkish : english;
    }

    /** The menu keeps its settings as lines like LANGUAGE = tr, see controls.rs. */
    private boolean isTurkish() {
        try {
            return read("settings.ini").matches("(?s)(.*\\n)?LANGUAGE = tr\\b.*");
        } catch (IOException e) {
            return false;
        }
    }

    private String read(String name) throws IOException {
        try (InputStream in = new FileInputStream(new File(getFilesDir(), name))) {
            ByteArrayOutputStream text = new ByteArrayOutputStream();
            copy(in, text);
            return new String(text.toByteArray(), StandardCharsets.UTF_8);
        }
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        rom = new File(getFilesDir(), "game.nds");
        save = new File(getFilesDir(), "game.sav");
        error = new File(getFilesDir(), "error.log");
        page = new LinearLayout(this);
        page.setOrientation(LinearLayout.VERTICAL);
        page.setGravity(Gravity.CENTER);
        int space = pixels(24);
        page.setPadding(space, space, space, space);
        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.addView(page);
        setContentView(scroll);
        plays = isBehind = state != null && state.getBoolean("plays");
        // The player has pressed Play in the launcher already
        if (state == null && getIntent().hasExtra("RECOMPLAUNCHER") && rom.exists()) play();
    }

    @Override
    protected void onSaveInstanceState(Bundle state) {
        super.onSaveInstanceState(state);
        state.putBoolean("plays", plays);
    }

    /** Also comes when the game is over. */
    @Override
    protected void onResume() {
        super.onResume();
        // Started from the launcher the game comes a moment after this page
        if (works || plays && !isBehind) return;
        isBehind = false;
        turkish = isTurkish();
        String message = null;
        if (plays) {
            plays = false;
            if (error.exists()) {
                try {
                    message = read("error.log");
                } catch (IOException e) {
                    message = e.toString();
                }
            }
        }
        show(message);
    }

    @Override
    protected void onPause() {
        super.onPause();
        isBehind = true;
    }

    private void show(String message) {
        page.removeAllViews();
        text("Hotel Dusk: Room 215", 28);
        if (message != null) text(message, 16);
        if (rom.exists()) {
            button(say("Oyna", "Play"), v -> play()).requestFocus();
            button(say("Yama ekle (.bps, .ips)", "Add a patch (.bps, .ips)"), v -> open(PATCH));
            button(say("Kaydı içeri al", "Import a saved game"), v -> open(SAVE_IN));
            if (save.exists()) button(say("Kaydı dışarı ver", "Export the saved game"), v -> {
                Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE);
                startActivityForResult(intent.setType("application/octet-stream").putExtra(Intent.EXTRA_TITLE, "game.sav"), SAVE_OUT);
            });
            button(say("Başka ROM seç", "Choose another ROM"), v -> open(ROM));
        } else {
            text(say("Oyun için kendi ROM'un gerekiyor: Avrupa sürümü, .nds ya da .zip.",
                "The game needs your own ROM: the European version, .nds or .zip."), 16);
            button(say("ROM seç", "Choose the ROM"), v -> open(ROM)).requestFocus();
        }
    }

    private void play() {
        plays = true;
        error.delete();
        Intent intent = new Intent(this, Game.class);
        if (getIntent().getExtras() != null) intent.putExtras(getIntent().getExtras());
        startActivity(intent);
    }

    private void open(int what) {
        startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"), what);
    }

    @Override
    protected void onActivityResult(int what, int result, Intent data) {
        if (result != RESULT_OK || data == null || data.getData() == null) return;
        Uri uri = data.getData();
        works = true;
        page.removeAllViews();
        text(say("Kopyalanıyor...", "Copying..."), 20);
        // A ROM has 128 MB; the page must not stand still so long
        new Thread(() -> {
            String message;
            try {
                message = transfer(what, uri);
            } catch (IOException | RuntimeException e) {
                message = say("Kopyalanamadı: ", "Could not be copied: ") + e.getMessage();
            }
            String shown = message;
            runOnUiThread(() -> {
                works = false;
                if (!isDestroyed()) show(shown);
            });
        }).start();
    }

    private String transfer(int what, Uri uri) throws IOException {
        if (what == SAVE_OUT) {
            try (InputStream in = new FileInputStream(save); OutputStream out = getContentResolver().openOutputStream(uri, "wt")) {
                copy(in, out);
            }
            return say("Kayıt dışarı verildi.", "The saved game was exported.");
        }
        // The game skips other files without a word
        if (what == PATCH && !name(uri).toLowerCase(java.util.Locale.ROOT).matches(".*\\.(bps|ips)")) {
            return say("Bu bir .bps ya da .ips dosyası değil: ", "This is not a .bps or .ips file: ") + name(uri);
        }
        File target = what == ROM ? rom : what == SAVE_IN ? save : new File(new File(getFilesDir(), "patches"), name(uri));
        target.getParentFile().mkdirs();
        File part = new File(getFilesDir(), "part");
        try (InputStream in = getContentResolver().openInputStream(uri); OutputStream out = new FileOutputStream(part)) {
            copy(in, out);
        }
        // Only a complete file takes the place of the old one
        if (what == SAVE_IN && save.exists()) save.renameTo(new File(getFilesDir(), "game.sav.old"));
        if (!part.renameTo(target)) throw new IOException(target.getName());
        return what == ROM ? null : say("Eklendi: ", "Added: ") + target.getName();
    }

    /** The name of a chosen file, without anything that could lead to another folder. */
    private String name(Uri uri) {
        String[] columns = {android.provider.OpenableColumns.DISPLAY_NAME};
        try (android.database.Cursor cursor = getContentResolver().query(uri, columns, null, null, null)) {
            if (cursor != null && cursor.moveToFirst() && cursor.getString(0) != null) {
                return new File(cursor.getString(0)).getName();
            }
        }
        return "patch.bps";
    }

    private static void copy(InputStream in, OutputStream out) throws IOException {
        byte[] bytes = new byte[1 << 16];
        for (int count; (count = in.read(bytes)) > 0;) out.write(bytes, 0, count);
    }

    private void text(String text, int size) {
        TextView view = new TextView(this);
        view.setText(text);
        view.setTextSize(size);
        view.setGravity(Gravity.CENTER);
        view.setPadding(0, 0, 0, pixels(16));
        page.addView(view);
    }

    private Button button(String text, View.OnClickListener action) {
        Button button = new Button(this);
        button.setText(text);
        button.setAllCaps(false);
        button.setOnClickListener(action);
        page.addView(button, new LinearLayout.LayoutParams(pixels(320), LinearLayout.LayoutParams.WRAP_CONTENT));
        return button;
    }

    private int pixels(int size) {
        return (int) (size * getResources().getDisplayMetrics().density);
    }
}
