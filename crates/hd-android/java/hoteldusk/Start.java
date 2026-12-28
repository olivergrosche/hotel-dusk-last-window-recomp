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
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;

/**
 * The first page of the app: asks for the player's ROMs and which game to start. Also
 * takes patches and saved games in and out, since nobody can look into the folder
 * of an app. Source: developer.android.com, "Access documents and other files from
 * shared storage".
 */
public class Start extends Activity {
    private static final int ROM = 1, PATCH = 2, SAVE_IN = 3, SAVE_OUT = 4;

    /** The games, with the code in their ROM, their files and the folder of their patches. */
    private enum Title {
        HOTEL_DUSK("Hotel Dusk: Room 215", "AWIP", "game", "patches"),
        LAST_WINDOW("Last Window: The Secret of Cape West", "YLUP", "last-window", "patches-last-window");

        final String name, code, file, patches;

        Title(String name, String code, String file, String patches) {
            this.name = name;
            this.code = code;
            this.file = file;
            this.patches = patches;
        }
    }

    private File error;
    /** The game whose files are shown, or whose file is being chosen. */
    private Title files;
    private LinearLayout page;
    /** The game was started, and is in front of this page; a file is being copied. */
    private boolean plays, isBehind, works;

    /** That of the menu of the game: en, de or tr. */
    private String language = "en";

    private String say(String turkish, String english, String german) {
        return language.equals("tr") ? turkish : language.equals("de") ? german : english;
    }

    /** The menu keeps its settings as lines like LANGUAGE = tr, see controls.rs. Before
     * the first start it is the language of the device. */
    private String findLanguage() {
        try {
            for (String line : read("settings.ini").split("\n")) {
                if (line.startsWith("LANGUAGE = ")) return line.substring(11).trim();
            }
        } catch (IOException e) {
            // There is none yet
        }
        return java.util.Locale.getDefault().getLanguage();
    }

    private File rom(Title title) {
        return new File(getFilesDir(), title.file + ".nds");
    }

    private File save(Title title) {
        return new File(getFilesDir(), title.file + ".sav");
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
        if (state != null && state.getString("files") != null) files = Title.valueOf(state.getString("files"));
    }

    @Override
    protected void onSaveInstanceState(Bundle state) {
        super.onSaveInstanceState(state);
        state.putBoolean("plays", plays);
        // The app may be stopped while the player chooses a file
        if (files != null) state.putString("files", files.name());
    }

    /** Also comes when the game is over. */
    @Override
    protected void onResume() {
        super.onResume();
        // Started from the launcher the game comes a moment after this page
        if (works || plays && !isBehind) return;
        isBehind = false;
        language = findLanguage();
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
        if (message != null) text(message, 16);
        if (files != null) {
            showFiles(files);
            return;
        }
        boolean hasAll = true;
        for (Title title : Title.values()) {
            if (!rom(title).exists()) {
                hasAll = false;
                continue;
            }
            text(title.name, 24);
            Button play = button(say("Oyna", "Play", "Spielen"), v -> play(title));
            if (title == Title.HOTEL_DUSK || !rom(Title.HOTEL_DUSK).exists()) play.requestFocus();
            button(say("Kayıt ve yamalar", "Saved game and patches", "Spielstand und Patches"), v -> {
                files = title;
                show(null);
            });
            space();
        }
        if (hasAll) return;
        text(say("Her oyun için kendi ROM'un gerekiyor: Avrupa sürümü, .nds ya da .zip.",
            "Each game needs your own ROM: the European version, .nds or .zip.",
            "Jedes Spiel braucht deine eigene ROM: die europäische Fassung, als .nds oder .zip."), 16);
        for (Title title : Title.values()) {
            if (!rom(title).exists()) text(title.name + " (" + title.code + ")", 14);
        }
        button(say("ROM ekle", "Add a ROM", "ROM hinzufügen"), v -> open(ROM));
    }

    /** What the player can do with the files of a game. */
    private void showFiles(Title title) {
        text(title.name, 24);
        button(say("Yama ekle (.bps, .ips)", "Add a patch (.bps, .ips)", "Patch hinzufügen (.bps, .ips)"), v -> open(PATCH)).requestFocus();
        button(say("Kaydı içeri al", "Import a saved game", "Spielstand einlesen"), v -> open(SAVE_IN));
        if (save(title).exists()) button(say("Kaydı dışarı ver", "Export the saved game", "Spielstand ausgeben"), v -> {
            Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE);
            startActivityForResult(intent.setType("application/octet-stream").putExtra(Intent.EXTRA_TITLE, title.file + ".sav"), SAVE_OUT);
        });
        button(say("Başka ROM seç", "Choose another ROM", "Andere ROM wählen"), v -> open(ROM));
        button(say("Geri", "Back", "Zurück"), v -> {
            files = null;
            show(null);
        });
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        if (files == null || works) {
            super.onBackPressed();
            return;
        }
        files = null;
        show(null);
    }

    private void play(Title title) {
        plays = true;
        error.delete();
        Intent intent = new Intent(this, Game.class).putExtra("HD_ROM", rom(title).getName());
        if (getIntent().getExtras() != null) intent.putExtras(getIntent().getExtras());
        startActivity(intent);
    }

    /** The game of a ROM, also in a zip. Null if it is none that the app knows. */
    private static Title find(File file) throws IOException {
        byte[] start = new byte[16];
        try (InputStream in = new FileInputStream(file)) {
            if (!fill(in, start)) return null;
        }
        if (start[0] == 'P' && start[1] == 'K') {
            try (ZipInputStream zip = new ZipInputStream(new FileInputStream(file))) {
                ZipEntry entry;
                do {
                    entry = zip.getNextEntry();
                    if (entry == null) return null;
                } while (!entry.getName().toLowerCase(java.util.Locale.ROOT).endsWith(".nds"));
                if (!fill(zip, start)) return null;
            }
        }
        String code = new String(start, 12, 4, StandardCharsets.ISO_8859_1);
        for (Title title : Title.values()) {
            if (title.code.equals(code)) return title;
        }
        return null;
    }

    private static boolean fill(InputStream in, byte[] bytes) throws IOException {
        int count = 0;
        for (int more; count < bytes.length && (more = in.read(bytes, count, bytes.length - count)) > 0;) count += more;
        return count == bytes.length;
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
        text(say("Kopyalanıyor...", "Copying...", "Wird kopiert …"), 20);
        // A ROM has 128 MB; the page must not stand still so long
        new Thread(() -> {
            String message;
            try {
                message = transfer(what, uri);
            } catch (IOException | RuntimeException e) {
                message = say("Kopyalanamadı: ", "Could not be copied: ", "Kopieren ging nicht: ") + e.getMessage();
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
            try (InputStream in = new FileInputStream(save(files)); OutputStream out = getContentResolver().openOutputStream(uri, "wt")) {
                copy(in, out);
            }
            return say("Kayıt dışarı verildi.", "The saved game was exported.", "Der Spielstand wurde ausgegeben.");
        }
        // The game skips other files without a word
        if (what == PATCH && !name(uri).toLowerCase(java.util.Locale.ROOT).matches(".*\\.(bps|ips)")) {
            return say("Bu bir .bps ya da .ips dosyası değil: ", "This is not a .bps or .ips file: ", "Das ist keine .bps- oder .ips-Datei: ") + name(uri);
        }
        File part = new File(getFilesDir(), "part");
        try (InputStream in = getContentResolver().openInputStream(uri); OutputStream out = new FileOutputStream(part)) {
            copy(in, out);
        }
        File target;
        if (what == ROM) {
            Title title = find(part);
            if (title == null) {
                part.delete();
                return say("Bu dosya iki oyundan birinin Avrupa ROM'u değil.", "This file is not a European ROM of one of the two games.",
                    "Diese Datei ist keine europäische ROM eines der beiden Spiele.");
            }
            target = rom(title);
        } else {
            target = what == SAVE_IN ? save(files) : new File(new File(getFilesDir(), files.patches), name(uri));
        }
        target.getParentFile().mkdirs();
        // Only a complete file takes the place of the old one
        if (what == SAVE_IN && target.exists()) target.renameTo(new File(getFilesDir(), target.getName() + ".old"));
        if (!part.renameTo(target)) throw new IOException(target.getName());
        return what == ROM ? null : say("Eklendi: ", "Added: ", "Hinzugefügt: ") + target.getName();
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

    private void space() {
        page.addView(new View(this), new LinearLayout.LayoutParams(1, pixels(24)));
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
