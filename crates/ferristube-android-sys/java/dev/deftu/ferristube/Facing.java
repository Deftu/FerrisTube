package dev.deftu.ferristube;

import android.content.Context;
import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;

/** Where the back of the phone points to, for looking around in a video by turning the phone. */
final class Facing {
    /** In microseconds: about as often as the display shows another picture. */
    private static final int EVERY = 10_000;
    private static final double PARTS_OF_A_DEGREE = 1e6;

    private static Listener listener;

    private Facing() {}

    static boolean isKnown(Context context) {
        return sensor(context.getSystemService(SensorManager.class)) != null;
    }

    static synchronized void watch(Context context, boolean isWanted) {
        SensorManager sensors = context.getSystemService(SensorManager.class);
        if (listener != null) {
            sensors.unregisterListener(listener);
            listener = null;
        }
        Sensor sensor = isWanted ? sensor(sensors) : null;
        if (sensor != null) {
            listener = new Listener();
            sensors.registerListener(listener, sensor, EVERY);
        }
    }

    /** Without the compass, as magnets and metal around the phone would turn the picture. */
    private static Sensor sensor(SensorManager sensors) {
        return sensors == null ? null : sensors.getDefaultSensor(Sensor.TYPE_GAME_ROTATION_VECTOR);
    }

    private static final class Listener implements SensorEventListener {
        /** What becomes of the phone's own directions, row by row: to its right, to its top, and out of its screen. */
        private final float[] turned = new float[9];

        @Override
        public void onSensorChanged(SensorEvent event) {
            SensorManager.getRotationMatrixFromVector(turned, event.values);
            double right = -turned[2];
            double ahead = -turned[5];
            double up = Math.max(-1, Math.min(1, -turned[8]));
            Events.happened(Events.FACING, "", pack(Math.atan2(right, ahead)) << 32 | pack(Math.asin(up)) & 0xFFFFFFFFL);
        }

        private static long pack(double angle) {
            return Math.round(Math.toDegrees(angle) * PARTS_OF_A_DEGREE);
        }

        @Override
        public void onAccuracyChanged(Sensor sensor, int accuracy) {}
    }
}
