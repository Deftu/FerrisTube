#!/usr/bin/env bash
# Builds FFmpeg and dav1d for 64-bit Android phones, as static libraries with only what the app uses. Runs on Windows
# in the shell of MSYS2 (packages: make, diffutils, perl, and a GCC for Windows), and on Linux and macOS. Meson and Ninja have to be on the
# PATH, and so does the computer's own compiler, or HOST_CC names it.
#
#   ANDROID_NDK=<folder of the NDK> ffmpeg.sh <folder with the unpacked sources> <folder for the result>
#
# The sources are https://ffmpeg.org/releases/ffmpeg-8.1.4.tar.xz, signed with the key
# FCF986EA15E6E293A5644F10B4322F04D67658D8, and https://downloads.videolan.org/pub/videolan/dav1d/1.5.5/dav1d-1.5.5.tar.xz.
# Then build the app with FFMPEG_DIR set to the result. FFmpeg is under the LGPL 2.1 or later in this form, dav1d under
# the BSD 2-Clause License.
set -euo pipefail

FFMPEG=ffmpeg-8.1.4
DAV1D=dav1d-1.5.5
API=29
JOBS=${JOBS:-3}

: "${ANDROID_NDK:?has to name the folder of the NDK}"
sources=$(cd "${1:?names the folder with the sources}" && pwd)
mkdir -p "${2:?names the folder for the result}"
result=$(cd "$2" && pwd)

# Programs that aren't made for this shell want Windows' own paths.
native() { if command -v cygpath > /dev/null; then cygpath -m "$1"; else printf %s "$1"; fi; }
bin=$(echo "$(native "$ANDROID_NDK")"/toolchains/llvm/prebuilt/*/bin)
exe=; [[ -e $bin/clang.exe ]] && exe=.exe
target=aarch64-linux-android$API
flags='-Oz -fPIC -ffunction-sections -fdata-sections'

build=$result/build
rm -rf "$build"; mkdir -p "$build/dav1d" "$build/ffmpeg" "$build/tmp"
# For the compilers and for FFmpeg's configure.
TMPDIR=$(native "$build/tmp"); TMP=$TMPDIR; TEMP=$TMPDIR
export TMPDIR TMP TEMP
cat > "$build/android.ini" <<EOF
[binaries]
c = ['$bin/clang$exe', '--target=$target']
ar = '$bin/llvm-ar$exe'
strip = '$bin/llvm-strip$exe'
[host_machine]
system = 'android'
cpu_family = 'aarch64'
cpu = 'aarch64'
endian = 'little'
EOF
# Meson wants a prefix of the phone's kind, which this shell would turn into one of Windows.
MSYS2_ARG_CONV_EXCL=--prefix meson setup "$(native "$build/dav1d")" "$(native "$sources/$DAV1D")" --cross-file "$(native "$build/android.ini")" \
    --prefix=/usr --libdir lib --buildtype release --default-library static \
    -Denable_tools=false -Denable_tests=false -Db_staticpic=true
ninja -C "$(native "$build/dav1d")" -j "$JOBS"
DESTDIR=$(native "$build/installed") meson install -C "$(native "$build/dav1d")" --no-rebuild
mkdir -p "$result/include" "$result/lib"
cp -r "$build/installed/usr/include/dav1d" "$result/include/"
cp "$build/installed/usr/lib/libdav1d.a" "$result/lib/"

# Stands in for pkg-config, which FFmpeg only asks about dav1d.
cat > "$build/pkg-config" <<EOF
#!/bin/sh
case "\$*" in
    *--version*) echo 2.0;;
    *--exists*dav1d*) exit 0;;
    *--cflags*dav1d*) echo "-I$(native "$result")/include";;
    *--libs*dav1d*) echo "-L$(native "$result")/lib -ldav1d";;
    *) exit 1;;
esac
EOF
chmod +x "$build/pkg-config"

list() { local kind=$1 name; shift; for name; do printf -- '--enable-%s=%s ' "$kind" "$name"; done; }
cd "$build/ffmpeg"
# shellcheck disable=SC2046
"$sources/$FFMPEG/configure" --prefix="$result" --enable-cross-compile --target-os=android --arch=aarch64 --cpu=armv8-a \
    --cc="$bin/clang$exe --target=$target" --cxx="$bin/clang++$exe --target=$target" --ld="$bin/clang$exe --target=$target" \
    --ar="$bin/llvm-ar$exe" --nm="$bin/llvm-nm$exe" --ranlib="$bin/llvm-ranlib$exe" --strip="$bin/llvm-strip$exe" \
    --host-cc="${HOST_CC:-gcc}" --pkg-config="$build/pkg-config" --extra-cflags="$flags" \
    --enable-static --disable-shared --enable-pic --disable-debug \
    --disable-everything --disable-autodetect --disable-programs --disable-doc --disable-avdevice --disable-network \
    --enable-jni --enable-mediacodec --enable-libdav1d --enable-zlib \
    $(list decoder h264 vp9 libdav1d h264_mediacodec vp9_mediacodec av1_mediacodec aac opus vorbis ac3 eac3) \
    $(list parser h264 vp9 av1 aac opus vorbis ac3) \
    $(list demuxer mov matroska mpegts aac ac3 eac3 mp3 ogg) \
    $(list muxer mp4 ipod matroska matroska_audio webm opus) \
    $(list bsf h264_mp4toannexb aac_adtstoasc vp9_superframe vp9_superframe_split av1_metadata av1_frame_merge extract_extradata) \
    $(list filter abuffer abuffersink anull atrim aresample aformat atempo) \
    --enable-protocol=file || { tail -40 ffbuild/config.log; exit 1; }
make -j "$JOBS"
make install
mkdir -p "$result/licenses"
cp "$sources/$FFMPEG/COPYING.LGPLv2.1" "$result/licenses/ffmpeg.txt"
cp "$sources/$DAV1D/COPYING" "$result/licenses/dav1d.txt"
rm -rf "$build"
ls -l "$result"/lib/*.a
