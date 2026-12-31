#!/usr/bin/env bash
# Builds FFmpeg and dav1d for iPhones and iPads, or for the simulator on a Mac with Apple's processor, as static libraries
# with only what the app uses. Needs a Mac with Xcode, and Meson and Ninja on the PATH.
#
#   ffmpeg.sh iphoneos|iphonesimulator <folder with the unpacked sources> <folder for the result>
#
# The sources are the same as for Android: ../android/ffmpeg.sh says where they are. Then build the app with FFMPEG_DIR
# set to the result. FFmpeg is under the LGPL 2.1 or later in this form, dav1d under the BSD 2-Clause License.
set -euo pipefail

FFMPEG=ffmpeg-8.1.4
DAV1D=dav1d-1.5.5
OLDEST=15.0
JOBS=${JOBS:-3}

sdk=${1:?has to be iphoneos or iphonesimulator}
sources=$(cd "${2:?names the folder with the sources}" && pwd)
mkdir -p "${3:?names the folder for the result}"
result=$(cd "$3" && pwd)
case $sdk in
    iphoneos) target=arm64-apple-ios$OLDEST;;
    iphonesimulator) target=arm64-apple-ios$OLDEST-simulator;;
    *) echo "$sdk isn't one of Apple's phones" >&2; exit 1;;
esac

root=$(xcrun --sdk "$sdk" --show-sdk-path)
clang=$(xcrun --sdk "$sdk" --find clang)
ar=$(xcrun --sdk "$sdk" --find ar)
flags='-Oz'

build=$result/build
rm -rf "$build"; mkdir -p "$build/dav1d" "$build/ffmpeg"
cat > "$build/ios.ini" <<EOI
[binaries]
c = ['$clang', '-target', '$target', '-isysroot', '$root']
ar = '$ar'
strip = '$(xcrun --sdk "$sdk" --find strip)'
[host_machine]
system = 'darwin'
subsystem = 'ios'
cpu_family = 'aarch64'
cpu = 'aarch64'
endian = 'little'
EOI
meson setup "$build/dav1d" "$sources/$DAV1D" --cross-file "$build/ios.ini" \
    --prefix="$result" --libdir lib --buildtype release --default-library static \
    -Denable_tools=false -Denable_tests=false -Db_staticpic=true
ninja -C "$build/dav1d" -j "$JOBS"
meson install -C "$build/dav1d" --no-rebuild

# Stands in for pkg-config, which FFmpeg only asks about dav1d.
cat > "$build/pkg-config" <<EOP
#!/bin/sh
case "\$*" in
    *--version*) echo 2.0;;
    *--exists*dav1d*) exit 0;;
    *--cflags*dav1d*) echo "-I$result/include";;
    *--libs*dav1d*) echo "-L$result/lib -ldav1d";;
    *) exit 1;;
esac
EOP
chmod +x "$build/pkg-config"

list() { local kind=$1 name; shift; for name; do printf -- '--enable-%s=%s ' "$kind" "$name"; done; }
cd "$build/ffmpeg"
# shellcheck disable=SC2046
"$sources/$FFMPEG/configure" --prefix="$result" --enable-cross-compile --target-os=darwin --arch=arm64 \
    --cc="$clang" --as="$clang" --ar="$ar" --nm="$(xcrun --sdk "$sdk" --find nm)" \
    --ranlib="$(xcrun --sdk "$sdk" --find ranlib)" --strip="$(xcrun --sdk "$sdk" --find strip)" \
    --host-cc="$(xcrun --sdk macosx --find clang) -isysroot $(xcrun --sdk macosx --show-sdk-path)" \
    --pkg-config="$build/pkg-config" \
    --extra-cflags="-target $target -isysroot $root $flags" --extra-ldflags="-target $target -isysroot $root" \
    --enable-static --disable-shared --enable-pic --disable-debug \
    --disable-everything --disable-autodetect --disable-programs --disable-doc --disable-avdevice --disable-network \
    --enable-videotoolbox --enable-libdav1d --enable-zlib \
    $(list decoder h264 vp9 av1 libdav1d aac opus vorbis ac3 eac3) \
    $(list hwaccel h264_videotoolbox vp9_videotoolbox av1_videotoolbox) \
    $(list parser h264 vp9 av1 aac opus vorbis ac3) \
    $(list demuxer mov matroska mpegts aac ac3 eac3 mp3 ogg) \
    $(list muxer mp4 ipod matroska matroska_audio webm opus) \
    $(list bsf h264_mp4toannexb aac_adtstoasc vp9_superframe vp9_superframe_split av1_metadata av1_frame_merge extract_extradata) \
    $(list filter abuffer abuffersink anull atrim aresample aformat atempo) \
    --enable-protocol=file || { tail -40 ffbuild/config.log; exit 1; }
# Something that configure leaves out because it's missing would only be noticed on a phone.
for wanted in H264_VIDEOTOOLBOX_HWACCEL VP9_VIDEOTOOLBOX_HWACCEL AV1_VIDEOTOOLBOX_HWACCEL LIBDAV1D_DECODER; do
    grep -q "CONFIG_$wanted 1" config_components.h || { echo "FFmpeg has no $wanted"; exit 1; }
done
make -j "$JOBS"
make install
mkdir -p "$result/licenses"
cp "$sources/$FFMPEG/COPYING.LGPLv2.1" "$result/licenses/ffmpeg.txt"
cp "$sources/$DAV1D/COPYING" "$result/licenses/dav1d.txt"
rm -rf "$build"
ls -l "$result"/lib/*.a
