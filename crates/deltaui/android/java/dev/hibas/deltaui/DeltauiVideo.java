package dev.hibas.deltaui;

import android.app.Activity;
import android.graphics.ImageFormat;
import android.media.Image;
import android.media.ImageReader;
import android.media.MediaPlayer;
import android.media.PlaybackParams;
import android.net.Uri;
import android.os.Handler;
import android.os.HandlerThread;

import java.nio.ByteBuffer;
import java.util.HashMap;

/**
 * Video for {@code deltaui::video}: a {@link MediaPlayer} (the framework's, no extra library) per
 * video, drawing into an {@link ImageReader}. The planes of every picture go to Rust, which
 * converts them and hands them to the video's surface. Players are addressed by the id Rust
 * gives them; each runs on a thread of its own, so none of the calls here blocks the UI.
 */
public final class DeltauiVideo {
    private DeltauiVideo() {}

    // What the player tells Rust (kept in step with src/video/android.rs).
    private static final int READY = 1;     // a: duration ms (<= 0: live), b: 1 if seekable
    private static final int SIZE = 2;      // a: width, b: height
    private static final int PLAYING = 3;
    private static final int PAUSED = 4;
    private static final int BUFFERING = 5;
    private static final int ENDED = 6;
    private static final int POSITION = 7;  // a: position ms, b: buffered ms

    private static native void nativeEvent(long id, int kind, long a, long b);

    private static native void nativeError(long id, String message);

    private static native void nativeFrame(long id, int width, int height,
            ByteBuffer y, int yRowStride, int yPixelStride,
            ByteBuffer u, int uRowStride, int uPixelStride,
            ByteBuffer v, int vRowStride, int vPixelStride);

    private static final HashMap<Long, Player> PLAYERS = new HashMap<Long, Player>();

    private static void event(long id, int kind, long a, long b) {
        try {
            nativeEvent(id, kind, a, b);
        } catch (UnsatisfiedLinkError e) {
            // The Rust side is not set up: nobody listens.
        }
    }

    private static final class Player implements MediaPlayer.OnPreparedListener,
            MediaPlayer.OnErrorListener, MediaPlayer.OnCompletionListener,
            MediaPlayer.OnInfoListener, MediaPlayer.OnBufferingUpdateListener,
            MediaPlayer.OnSeekCompleteListener, MediaPlayer.OnVideoSizeChangedListener,
            ImageReader.OnImageAvailableListener {
        final long id;
        final HandlerThread thread;
        final Handler handler;
        MediaPlayer mp;
        ImageReader reader;
        boolean prepared;
        boolean live;
        boolean wantedPlaying;
        boolean ended;
        boolean closed;
        boolean local;
        float rate = 1f;
        long bufferedMs;
        long durationMs;

        Player(long id) {
            this.id = id;
            thread = new HandlerThread("deltaui-video-" + id);
            thread.start();
            handler = new Handler(thread.getLooper());
        }

        final Runnable poll = new Runnable() {
            @Override public void run() {
                if (closed || mp == null || !prepared) return;
                // A finished player reports position 0: the end stays the end.
                if (ended) {
                    handler.postDelayed(this, 150);
                    return;
                }
                try {
                    long pos = mp.getCurrentPosition();
                    long buffered = local ? durationMs : Math.max(bufferedMs, pos);
                    event(id, POSITION, pos, buffered);
                } catch (IllegalStateException e) {
                    return;
                }
                handler.postDelayed(this, 150);
            }
        };

        void open(Activity activity, String address, String headers) {
            try {
                mp = new MediaPlayer();
                mp.setOnPreparedListener(this);
                mp.setOnErrorListener(this);
                mp.setOnCompletionListener(this);
                mp.setOnInfoListener(this);
                mp.setOnBufferingUpdateListener(this);
                mp.setOnSeekCompleteListener(this);
                mp.setOnVideoSizeChangedListener(this);
                if (address.startsWith("/")) {
                    local = true;
                    mp.setDataSource(address);
                } else {
                    Uri uri = Uri.parse(address);
                    local = "file".equals(uri.getScheme()) || "content".equals(uri.getScheme());
                    HashMap<String, String> map = new HashMap<String, String>();
                    for (String line : headers.split("\n")) {
                        int colon = line.indexOf(':');
                        if (colon > 0) map.put(line.substring(0, colon).trim(), line.substring(colon + 1).trim());
                    }
                    mp.setDataSource(activity, uri, map);
                }
                mp.prepareAsync();
            } catch (Exception e) {
                fail(String.valueOf(e));
            }
        }

        void fail(String message) {
            try {
                nativeError(id, message);
            } catch (UnsatisfiedLinkError e) {
                // nobody listens
            }
        }

        @Override public void onPrepared(MediaPlayer m) {
            prepared = true;
            durationMs = m.getDuration();
            live = durationMs <= 0;
            event(id, READY, live ? 0 : durationMs, live ? 0 : 1);
            if (local) bufferedMs = durationMs;
            applyRate();
            if (wantedPlaying) start();
            handler.post(poll);
        }

        @Override public void onVideoSizeChanged(MediaPlayer m, int w, int h) {
            if (w <= 0 || h <= 0) return;
            if (reader != null && reader.getWidth() == w && reader.getHeight() == h) return;
            // The pictures come at the size of the video: a reader of that size takes them.
            ImageReader old = reader;
            reader = ImageReader.newInstance(w, h, ImageFormat.YUV_420_888, 3);
            reader.setOnImageAvailableListener(this, handler);
            m.setSurface(reader.getSurface());
            if (old != null) old.close();
            event(id, SIZE, w, h);
        }

        @Override public void onImageAvailable(ImageReader r) {
            Image image = null;
            try {
                image = r.acquireLatestImage();
                if (image == null || closed) return;
                Image.Plane[] p = image.getPlanes();
                if (p.length < 3) return;
                nativeFrame(id, image.getWidth(), image.getHeight(),
                        p[0].getBuffer(), p[0].getRowStride(), p[0].getPixelStride(),
                        p[1].getBuffer(), p[1].getRowStride(), p[1].getPixelStride(),
                        p[2].getBuffer(), p[2].getRowStride(), p[2].getPixelStride());
            } catch (IllegalStateException | UnsatisfiedLinkError e) {
                // The reader was closed meanwhile, or Rust is not listening.
            } finally {
                if (image != null) image.close();
            }
        }

        @Override public boolean onError(MediaPlayer m, int what, int extra) {
            String name;
            switch (extra) {
                case -1004: name = "I/O error"; break;
                case -1007: name = "malformed media"; break;
                case -1010: name = "unsupported media"; break;
                case -110: name = "timed out"; break;
                default: name = "";
            }
            fail("MediaPlayer error " + what + "/" + extra + (name.isEmpty() ? "" : " (" + name + ")"));
            return true;
        }

        @Override public void onCompletion(MediaPlayer m) {
            ended = true;
            wantedPlaying = false;
            event(id, POSITION, durationMs, durationMs);
            event(id, ENDED, 0, 0);
        }

        @Override public boolean onInfo(MediaPlayer m, int what, int extra) {
            if (what == MediaPlayer.MEDIA_INFO_BUFFERING_START && wantedPlaying) {
                event(id, BUFFERING, 0, 0);
            } else if (what == MediaPlayer.MEDIA_INFO_BUFFERING_END && wantedPlaying) {
                event(id, PLAYING, 0, 0);
            }
            return false;
        }

        @Override public void onBufferingUpdate(MediaPlayer m, int percent) {
            if (durationMs > 0) bufferedMs = durationMs * percent / 100;
        }

        @Override public void onSeekComplete(MediaPlayer m) {
            event(id, POSITION, m.getCurrentPosition(), Math.max(bufferedMs, m.getCurrentPosition()));
        }

        void applyRate() {
            if (mp == null || !prepared) return;
            try {
                PlaybackParams params = new PlaybackParams();
                params.setSpeed(rate);
                mp.setPlaybackParams(params);
                // Setting the speed can start a paused player.
                if (!wantedPlaying && mp.isPlaying()) mp.pause();
            } catch (IllegalStateException | IllegalArgumentException e) {
                // A source that can't change speed keeps its own.
            }
        }

        void start() {
            try {
                if (ended) {
                    ended = false;
                    mp.seekTo(0, MediaPlayer.SEEK_CLOSEST);
                }
                mp.start();
                applyRate();
                event(id, PLAYING, 0, 0);
            } catch (IllegalStateException e) {
                fail(String.valueOf(e));
            }
        }

        void release() {
            closed = true;
            handler.removeCallbacksAndMessages(null);
            try {
                if (mp != null) mp.release();
            } catch (RuntimeException e) {
                // gone already
            }
            mp = null;
            if (reader != null) reader.close();
            reader = null;
            thread.quitSafely();
        }
    }

    private static Player player(long id) {
        synchronized (PLAYERS) {
            return PLAYERS.get(id);
        }
    }

    /** The directory for files that only live as long as a video plays. */
    public static String cacheDir(Activity activity) {
        return activity.getCacheDir().getAbsolutePath();
    }

    /** Opens {@code address} (a path or a URI); {@code headers} are {@code Name: value} lines. */
    public static void open(final Activity activity, final long id, final String address,
            final String headers) {
        final Player p = new Player(id);
        synchronized (PLAYERS) {
            PLAYERS.put(id, p);
        }
        p.handler.post(new Runnable() {
            @Override public void run() {
                p.open(activity, address, headers);
            }
        });
    }

    public static void play(Activity activity, long id) {
        final Player p = player(id);
        if (p == null) return;
        p.handler.post(new Runnable() {
            @Override public void run() {
                p.wantedPlaying = true;
                if (p.prepared && !p.closed) p.start();
            }
        });
    }

    public static void pause(Activity activity, long id) {
        final Player p = player(id);
        if (p == null) return;
        p.handler.post(new Runnable() {
            @Override public void run() {
                p.wantedPlaying = false;
                if (p.prepared && !p.closed && !p.ended) {
                    try {
                        p.mp.pause();
                        event(p.id, PAUSED, 0, 0);
                    } catch (IllegalStateException e) {
                        // not in a state to pause
                    }
                }
            }
        });
    }

    public static void seek(Activity activity, long id, final long ms) {
        final Player p = player(id);
        if (p == null) return;
        p.handler.post(new Runnable() {
            @Override public void run() {
                if (p.prepared && !p.closed && !p.live) {
                    boolean wasEnded = p.ended;
                    p.ended = false;
                    p.mp.seekTo((int) ms, MediaPlayer.SEEK_CLOSEST);
                    if (wasEnded && !p.wantedPlaying) event(p.id, PAUSED, 0, 0);
                    if (wasEnded && p.wantedPlaying) p.mp.start();
                }
            }
        });
    }

    public static void volume(Activity activity, long id, final double volume) {
        final Player p = player(id);
        if (p == null) return;
        p.handler.post(new Runnable() {
            @Override public void run() {
                if (p.mp != null && !p.closed) p.mp.setVolume((float) volume, (float) volume);
            }
        });
    }

    public static void rate(Activity activity, long id, final double rate) {
        final Player p = player(id);
        if (p == null) return;
        p.handler.post(new Runnable() {
            @Override public void run() {
                p.rate = (float) rate;
                p.applyRate();
            }
        });
    }

    public static void looping(Activity activity, long id, final boolean looping) {
        final Player p = player(id);
        if (p == null) return;
        p.handler.post(new Runnable() {
            @Override public void run() {
                if (p.mp != null && !p.closed) p.mp.setLooping(looping);
            }
        });
    }

    public static void close(Activity activity, long id) {
        final Player p;
        synchronized (PLAYERS) {
            p = PLAYERS.remove(id);
        }
        if (p == null) return;
        p.handler.post(new Runnable() {
            @Override public void run() {
                p.release();
            }
        });
    }
}
