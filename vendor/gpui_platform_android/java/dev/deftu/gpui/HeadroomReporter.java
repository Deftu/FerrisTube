package dev.deftu.gpui;

import android.os.Build;
import android.view.Display;
import java.util.function.Consumer;

/**
 * Tells the Rust side how many times as bright as white the display gets, which changes with its brightness and with
 * what else is on it. Only from Android 15 on, the first one where a SurfaceView can ask for more than white.
 */
final class HeadroomReporter implements Consumer<Display> {
    /**
     * Most HDR videos end at 1000 nits and have their white at 203. The view may ask for this all the time, because
     * Android only looks at it while the surface has colors that go above white.
     */
    private static final float WANTED = 1000f / 203f;

    private final GpuiView view;
    /** The one that this listens to. */
    private Display display;

    HeadroomReporter(GpuiView view) {
        this.view = view;
    }

    /** Null once the view is gone. */
    void follow(Display next) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.VANILLA_ICE_CREAM) {
            return;
        }
        Display capable = next != null && next.isHdr() && next.isHdrSdrRatioAvailable() ? next : null;
        if (display != capable) {
            if (display != null) {
                display.unregisterHdrSdrRatioChangedListener(this);
            }
            display = capable;
            if (capable != null) {
                view.setDesiredHdrHeadroom(WANTED);
                capable.registerHdrSdrRatioChangedListener(view.getContext().getMainExecutor(), this);
            }
        }
        if (next != null) {
            Native.headroom(view.id, capable == null ? 0 : capable.getHdrSdrRatio());
        }
    }

    @Override
    public void accept(Display changed) {
        if (changed == display) {
            Native.headroom(view.id, changed.getHdrSdrRatio());
        }
    }
}
