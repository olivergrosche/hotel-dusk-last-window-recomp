package hoteldusk;

import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.provider.DocumentsContract;
import android.view.WindowManager;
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
 * The first page of the app, which the Rust library draws, see front.rs. This part
 * starts the games and takes files in and out, since nobody can look into the folder
 * of an app. Source: developer.android.com, "Access documents and other files from
 * shared storage".
 */
public class Start extends Game {
    /** Waits until the page wants something: one of the numbers below, and 1 more for
     * Last Window, see player_android.rs. */
    static native int wish();
    /** The page looks for new files and for a message. */
    static native void look();

    private static final int QUIT = 0, PLAY = 2, ROM = 4, SAVE_IN = 6, SAVE_OUT = 8, PATCH = 10;

    /** The games, with the code in their ROM, their files and the folder of their patches. */
    private enum Title {
        HOTEL_DUSK("AWIP", "game", "patches"),
        LAST_WINDOW("YLUP", "last-window", "patches-last-window");

        final String code, file, patches;

        Title(String code, String file, String patches) {
            this.code = code;
            this.file = file;
            this.patches = patches;
        }
    }

    /** That of the menu of the game: en, de or tr. */
    private String language = "en";

    private String say(String turkish, String english, String german) {
        return language.equals("tr") ? turkish : language.equals("de") ? german : english;
    }

    /** The menu keeps its settings as lines like LANGUAGE = tr, see controls.rs. Before
     * the first start it is the language of the device. */
    private String findLanguage() {
        try (InputStream in = new FileInputStream(new File(getFilesDir(), "settings.ini"))) {
            ByteArrayOutputStream text = new ByteArrayOutputStream();
            copy(in, text);
            for (String line : new String(text.toByteArray(), StandardCharsets.UTF_8).split("\n")) {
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

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        Thread wishes = new Thread(() -> {
            while (true) {
                int wish = wish();
                runOnUiThread(() -> fulfil(wish));
            }
        });
        wishes.setDaemon(true);
        wishes.start();
    }

    /** Also comes when the game is over. */
    @Override
    protected void onResume() {
        super.onResume();
        look();
    }

    /** The library cannot start twice in a process. */
    @Override
    protected void onDestroy() {
        android.os.Process.killProcess(android.os.Process.myPid());
    }

    private void fulfil(int wish) {
        if (isFinishing()) return;
        Title title = Title.values()[wish & 1];
        switch (wish & ~1) {
            case QUIT:
                finishAndRemoveTask();
                break;
            case PLAY:
                Intent intent = new Intent(this, Game.class);
                if (getIntent().getExtras() != null) intent.putExtras(getIntent().getExtras());
                startActivity(intent.putExtra("HD_ROM", rom(title).getName()));
                break;
            case SAVE_OUT:
                ask(new Intent(Intent.ACTION_CREATE_DOCUMENT).setType("application/octet-stream").putExtra(Intent.EXTRA_TITLE, title.file + ".sav"), wish);
                break;
            default:
                ask(new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*"), wish);
        }
    }

    private void ask(Intent intent, int wish) {
        language = findLanguage();
        // Otherwise it begins with the files that were used last, where a ROM that was
        // copied from a PC is missing. A device that does not know this folder ignores it
        intent.putExtra(DocumentsContract.EXTRA_INITIAL_URI,
            DocumentsContract.buildDocumentUri("com.android.externalstorage.documents", "primary:Download"));
        try {
            startActivityForResult(intent.addCategory(Intent.CATEGORY_OPENABLE), wish);
        } catch (android.content.ActivityNotFoundException e) {
            // Some televisions have no page for files
            tell(say("Bu cihazda dosya seçici yok.", "This device has no app for choosing files.", "Auf diesem Gerät gibt es keine App zum Auswählen von Dateien."));
        }
    }

    /** Leaves a message for the first page. */
    private void tell(String message) {
        try (OutputStream out = new FileOutputStream(new File(getFilesDir(), "message.txt"))) {
            out.write(message.getBytes(StandardCharsets.UTF_8));
        } catch (IOException e) {
            // Then the page only shows the new files
        }
        look();
    }

    @Override
    protected void onActivityResult(int wish, int result, Intent data) {
        if (result != RESULT_OK || data == null || data.getData() == null) return;
        // The app may have been stopped meanwhile
        language = findLanguage();
        Uri uri = data.getData();
        tell(say("Kopyalanıyor...", "Copying...", "Wird kopiert …"));
        // A ROM has 128 MB; the page must not stand still so long
        new Thread(() -> {
            String message;
            try {
                message = transfer(wish & ~1, Title.values()[wish & 1], uri);
            } catch (IOException | RuntimeException e) {
                message = say("Kopyalanamadı: ", "Copying failed: ", "Kopieren fehlgeschlagen: ") + e.getMessage();
            }
            tell(message);
        }).start();
    }

    private String transfer(int what, Title title, Uri uri) throws IOException {
        if (what == SAVE_OUT) {
            try (InputStream in = new FileInputStream(save(title)); OutputStream out = getContentResolver().openOutputStream(uri, "wt")) {
                copy(in, out);
            }
            return say("Kayıt dışarı verildi.", "The saved game was exported.", "Der Spielstand wurde exportiert.");
        }
        // The game skips other files without a word
        if (what == PATCH && !name(uri).toLowerCase(java.util.Locale.ROOT).matches(".*\\.(bps|ips)")) {
            return say("Bu bir .bps ya da .ips dosyası değil: ", "This is not a .bps or .ips file: ", "Das ist keine .bps- oder .ips-Datei: ") + name(uri);
        }
        File part = File.createTempFile("part", null, getFilesDir());
        try {
            try (InputStream in = getContentResolver().openInputStream(uri); OutputStream out = new FileOutputStream(part)) {
                copy(in, out);
            }
            File target = what == SAVE_IN ? save(title) : new File(new File(getFilesDir(), title.patches), name(uri));
            if (what == ROM) {
                Title found = find(part);
                if (found == null) {
                    return say("Bu dosya iki oyundan birinin Avrupa ROM'u değil.", "This is not a European ROM of Hotel Dusk or Last Window.",
                        "Das ist keine europäische ROM von Hotel Dusk oder Last Window.");
                }
                target = rom(found);
            }
            target.getParentFile().mkdirs();
            // Only a complete file takes the place of the old one
            if (what == SAVE_IN && target.exists()) target.renameTo(new File(getFilesDir(), target.getName() + ".old"));
            if (!part.renameTo(target)) throw new IOException(target.getName());
            if (what == SAVE_IN) return say("Kayıt içeri alındı.", "The saved game was imported.", "Der Spielstand wurde importiert.");
            return say("Eklendi: ", "Added: ", "Hinzugefügt: ") + name(uri);
        } finally {
            part.delete();
        }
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
}
