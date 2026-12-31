import java.io.*; import java.util.*; import java.util.concurrent.*; import okhttp3.*; import okio.*;
/** The upload of the app (DavResourceCompat.putCompat): the copy writes 256 KB blocks into a pipe that OkHttp empties. */
public class Dav {
  static final OkHttpClient c = new OkHttpClient(); static final String U = "http://127.0.0.1/dav/f.bin";
  static final byte[] data = new byte[96_000_000];
  static double put(long pipeSize) throws Exception {
    Pipe pipe = new Pipe(pipeSize); CountDownLatch done = new CountDownLatch(1); int[] code = new int[1];
    RequestBody body = new RequestBody() { public MediaType contentType() { return null; } public boolean isOneShot() { return true; }
      public void writeTo(BufferedSink s) throws IOException { s.writeAll(pipe.source()); } };
    long t = System.nanoTime();
    c.newCall(new Request.Builder().url(U).put(body).build()).enqueue(new Callback() {
      public void onFailure(Call x, IOException e) { e.printStackTrace(); done.countDown(); }
      public void onResponse(Call x, Response r) { code[0] = r.code(); r.close(); done.countDown(); } });
    try (OutputStream o = Okio.buffer(pipe.sink()).outputStream()) { for (int i = 0; i < data.length; i += 262144) o.write(data, i, Math.min(262144, data.length - i)); }
    done.await(); if (code[0] / 100 != 2) throw new Error("HTTP " + code[0]);
    return data.length / 1e6 / ((System.nanoTime() - t) / 1e9);
  }
  static double get(boolean ranges) throws Exception {
    long t = System.nanoTime(); byte[] b = new byte[262144]; long total = 0;
    for (long at = 0; at < data.length; at += ranges ? 1 << 20 : data.length) {
      Request.Builder q = new Request.Builder().url(U).header("Accept-Encoding", "identity"); if (ranges) q.header("Range", "bytes=" + at + "-" + (at + (1 << 20) - 1));
      try (Response r = c.newCall(q.build()).execute()) { InputStream in = r.body().byteStream(); for (int n; (n = in.read(b)) > 0;) total += n; } }
    if (total != data.length) throw new Error("size " + total);
    return data.length / 1e6 / ((System.nanoTime() - t) / 1e9);
  }
  public static void main(String[] a) throws Exception {
    new Random(1).nextBytes(data); put(1 << 20);
    for (int i = 0; i < 3; i++) System.out.printf("RESULT upload 8 KB pipe %.0f MB/s, 1 MB pipe %.0f MB/s; download whole %.0f MB/s, in 1 MB ranges %.0f MB/s%n", put(8192), put(1 << 20), get(false), get(true));
    System.exit(0);
  }
}
