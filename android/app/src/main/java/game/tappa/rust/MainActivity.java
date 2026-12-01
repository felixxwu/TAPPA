package game.tappa.rust;

import android.app.NativeActivity;
import android.content.Intent;

/** NativeActivity that keeps the newest launch intent, so the game can read a sign-in link opened while it was already running. */
public class MainActivity extends NativeActivity {
    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
    }
}
