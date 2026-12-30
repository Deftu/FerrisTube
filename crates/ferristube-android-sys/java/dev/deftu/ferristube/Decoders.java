package dev.deftu.ferristube;

import android.content.Context;
import android.media.MediaCodecInfo;
import android.media.MediaCodecInfo.CodecCapabilities;
import android.media.MediaCodecInfo.CodecProfileLevel;
import android.media.MediaCodecList;

/** What the phone decodes by itself. */
final class Decoders {
    private static final int[][] SIZES = {{7680, 4320}, {3840, 2160}, {2560, 1440}, {1920, 1080}, {1280, 720}};
    private static final String VP9 = "video/x-vnd.on2.vp9";
    private static final String AV1 = "video/av01";

    private Decoders() {}

    /** The most pixels that an HDR video can have in VP9, then in AV1. 0 without a decoder for it. */
    static int[] largestHdr(Context context) {
        int[] largest = new int[2];
        for (MediaCodecInfo codec : new MediaCodecList(MediaCodecList.REGULAR_CODECS).getCodecInfos()) {
            if (codec.isEncoder() || !codec.isHardwareAccelerated()) {
                continue;
            }
            for (String type : codec.getSupportedTypes()) {
                if (type.equalsIgnoreCase(VP9)) {
                    largest[0] = Math.max(largest[0], pixels(codec.getCapabilitiesForType(type),
                        CodecProfileLevel.VP9Profile2HDR, CodecProfileLevel.VP9Profile2));
                } else if (type.equalsIgnoreCase(AV1)) {
                    largest[1] = Math.max(largest[1], pixels(codec.getCapabilitiesForType(type),
                        CodecProfileLevel.AV1ProfileMain10HDR10, CodecProfileLevel.AV1ProfileMain10));
                }
            }
        }
        return largest;
    }

    private static int pixels(CodecCapabilities capabilities, int profile, int otherProfile) {
        boolean isKnown = false;
        for (CodecProfileLevel known : capabilities.profileLevels) {
            isKnown |= known.profile == profile || known.profile == otherProfile;
        }
        if (!isKnown || capabilities.getVideoCapabilities() == null) {
            return 0;
        }
        for (int[] size : SIZES) {
            if (capabilities.getVideoCapabilities().isSizeSupported(size[0], size[1])) {
                return size[0] * size[1];
            }
        }
        return 0;
    }
}
