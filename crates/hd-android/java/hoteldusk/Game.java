package hoteldusk;

import android.app.NativeActivity;
import android.os.Bundle;
import android.os.VibrationEffect;
import android.os.Vibrator;
import android.system.ErrnoException;
import android.system.Os;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowManager;

/**
 * Shows the game, which is the Rust library, and hands over what the player does.
 * It runs in a process of its own, so that every start is a fresh one.
 * Sources: developer.android.com, "NativeActivity", "Handle controller actions".
 */
public class Game extends NativeActivity {
    static native void touch(int id, int phase, float x, float y);
    static native void back();
    /** Waits until the gamepad shall rumble, and says how strong, from 1 to 255. */
    static native int kick();
    static native void pad(int held, float x, float y, float rightX, float rightY);

    /** In the order of the buttons in pad/phone.rs. */
    private static final int[] KEYS = {
        KeyEvent.KEYCODE_BUTTON_A, KeyEvent.KEYCODE_BUTTON_B, KeyEvent.KEYCODE_BUTTON_X, KeyEvent.KEYCODE_BUTTON_Y,
        KeyEvent.KEYCODE_BUTTON_L1, KeyEvent.KEYCODE_BUTTON_R1, KeyEvent.KEYCODE_BUTTON_L2, KeyEvent.KEYCODE_BUTTON_R2,
        KeyEvent.KEYCODE_BUTTON_SELECT, KeyEvent.KEYCODE_BUTTON_START, KeyEvent.KEYCODE_BUTTON_THUMBL, KeyEvent.KEYCODE_BUTTON_THUMBR,
        KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT,
    };
    private static final int L2 = 6, R2 = 7, UP = 12, DOWN = 13, LEFT = 14, RIGHT = 15;

    /** Bits for the held buttons: from keys, and from axes, which some gamepads have instead. */
    private int keys, axes;
    private final float[] sticks = new float[4];

    @Override
    protected void onCreate(Bundle state) {
        try {
            Os.setenv("HD_FILES", getFilesDir().getPath(), true);
            Os.setenv("HD_LANGUAGE", java.util.Locale.getDefault().getLanguage(), true);
            Os.setenv("HD_LIBRARIES", getApplicationInfo().nativeLibraryDir, true);
            for (String name : new String[] {"HD_ROM", "RECOMPLAUNCHER", "RL_SESSION"}) {
                String value = getIntent().getStringExtra(name);
                if (value != null) Os.setenv(name, value, true);
            }
        } catch (ErrnoException e) {
            throw new RuntimeException(e);
        }
        System.loadLibrary("hoteldusk");
        super.onCreate(state);
        // Otherwise the events go past Java, and only a part of them reaches Rust
        getWindow().takeInputQueue(null);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        hideBars();
        if (!(this instanceof Start)) startRumble();
    }

    /** In milliseconds, as in pad.rs. The next kick begins again. */
    private static final int KICK = 100;

    private void startRumble() {
        Thread thread = new Thread(() -> {
            while (true) {
                int strength = kick();
                try {
                    Vibrator vibrator = findVibrator();
                    if (vibrator != null) vibrator.vibrate(VibrationEffect.createOneShot(KICK, strength));
                } catch (RuntimeException e) {
                    // The gamepad has just gone
                }
            }
        });
        thread.setDaemon(true);
        thread.start();
    }

    /** That of a gamepad. The phone or tablet itself never vibrates. */
    @SuppressWarnings("deprecation")
    private Vibrator findVibrator() {
        for (int id : InputDevice.getDeviceIds()) {
            InputDevice device = InputDevice.getDevice(id);
            if (device == null || device.isVirtual() || !device.supportsSource(InputDevice.SOURCE_GAMEPAD)) continue;
            if (device.getVibrator().hasVibrator()) return device.getVibrator();
        }
        return null;
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) hideBars();
        keys = axes = 0;
        send();
    }

    @SuppressWarnings("deprecation")
    private void hideBars() {
        getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY | View.SYSTEM_UI_FLAG_FULLSCREEN
            | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_LAYOUT_STABLE
            | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
    }

    @Override
    public boolean dispatchTouchEvent(MotionEvent event) {
        int action = event.getActionMasked(), index = event.getActionIndex();
        switch (action) {
            case MotionEvent.ACTION_DOWN:
            case MotionEvent.ACTION_POINTER_DOWN:
                finger(event, index, 0);
                break;
            case MotionEvent.ACTION_UP:
            case MotionEvent.ACTION_POINTER_UP:
                finger(event, index, 2);
                break;
            case MotionEvent.ACTION_MOVE:
                for (int i = 0; i < event.getPointerCount(); i++) finger(event, i, 1);
                break;
            case MotionEvent.ACTION_CANCEL:
                for (int i = 0; i < event.getPointerCount(); i++) finger(event, i, 2);
                break;
        }
        return true;
    }

    private static void finger(MotionEvent event, int index, int phase) {
        touch(event.getPointerId(index), phase, event.getX(index), event.getY(index));
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        int code = event.getKeyCode();
        boolean down = event.getAction() == KeyEvent.ACTION_DOWN;
        for (int i = 0; i < KEYS.length; i++) {
            if (KEYS[i] == code) {
                // One that was held before this page came does not count
                if (down && event.getRepeatCount() > 0) return true;
                keys = down ? keys | 1 << i : keys & ~(1 << i);
                send();
                return true;
            }
        }
        // Many gamepads send their button B as "back", too
        if (code == KeyEvent.KEYCODE_BACK) {
            if (down && event.getRepeatCount() == 0 && !event.isFromSource(InputDevice.SOURCE_GAMEPAD)) back();
            return true;
        }
        return super.dispatchKeyEvent(event);
    }

    @Override
    public boolean dispatchGenericMotionEvent(MotionEvent event) {
        if (!event.isFromSource(InputDevice.SOURCE_JOYSTICK) || event.getAction() != MotionEvent.ACTION_MOVE) {
            return super.dispatchGenericMotionEvent(event);
        }
        float x = event.getAxisValue(MotionEvent.AXIS_HAT_X), y = event.getAxisValue(MotionEvent.AXIS_HAT_Y);
        float left = Math.max(event.getAxisValue(MotionEvent.AXIS_LTRIGGER), event.getAxisValue(MotionEvent.AXIS_BRAKE));
        float right = Math.max(event.getAxisValue(MotionEvent.AXIS_RTRIGGER), event.getAxisValue(MotionEvent.AXIS_GAS));
        axes = bit(LEFT, x < -0.5f) | bit(RIGHT, x > 0.5f) | bit(UP, y < -0.5f) | bit(DOWN, y > 0.5f)
            | bit(L2, left > 0.5f) | bit(R2, right > 0.5f);
        int[] parts = {MotionEvent.AXIS_X, MotionEvent.AXIS_Y, MotionEvent.AXIS_Z, MotionEvent.AXIS_RZ};
        for (int i = 0; i < parts.length; i++) sticks[i] = event.getAxisValue(parts[i]);
        send();
        return true;
    }

    private static int bit(int number, boolean set) {
        return set ? 1 << number : 0;
    }

    private void send() {
        pad(keys | axes, sticks[0], sticks[1], sticks[2], sticks[3]);
    }
}
