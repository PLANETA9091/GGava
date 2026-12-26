import java.io.*;
import java.net.*;
import java.nio.charset.StandardCharsets;

/**
 * In-process MC status ping (b254). Architecture for the cooperative VM:
 *
 *   - main(): starts the SERVER thread (net.minecraft.server.Main) and the
 *     PING loop thread, then parks in a long Thread.sleep — every sleep is
 *     a body-serving drain.
 *   - The server body is a long-running rec: once served it runs the whole
 *     boot inside its serve slot; its per-tick Thread.sleep(50) drains
 *     serve the PING loop body.
 *   - PingLoop (admitted by the runtime as a loop body, like netty's
 *     ThreadExecutorMap$2) re-runs from the top on every serve pass with
 *     all state in statics: one attempt-step per pass. A failed attempt
 *     (the sandbox's optimistic connect on a not-yet-open port reads back
 *     ENOTCONN) closes the socket and the NEXT pass retries, so the boot
 *     always progresses between passes.
 *
 * Protocol: vanilla handshake (0x00, next-state=1) + status request, then
 * ping/pong. All writes are byte[] writes — the single-byte
 * SocketOutputStream.write(int) path raises a bogus Preconditions error
 * AFTER the bytes reach the dispatcher.
 */
public class MCPingInProc26 {
    static final int PROTO = 763;

    public static void main(String[] args) throws Exception {
        // The ping thread starts FIRST: its inline run() makes attempt 1
        // (the port is not open yet — the optimistic connect fails at the
        // first read), then parks, which self-registers the rec so the
        // server's tick sleeps re-serve it every pass. Then the server
        // boots on the ROOT body (the proven boot path) and its per-tick
        // Thread.sleep drains drive everything.
        System.out.println("[main] before ping start");
        System.out.flush();
        PingThread ping = new PingThread("mc-ping-loop");
        ping.start();
        System.out.println("[main] after ping start");
        System.out.flush();
        net.minecraft.server.Main.main(new String[]{"--nogui"});
    }

    static void writeVarint(OutputStream o, int v) throws IOException {
        while (true) {
            if ((v & ~0x7F) == 0) { o.write(v); return; }
            o.write((v & 0x7F) | 0x80);
            v >>>= 7;
        }
    }

    public static class PingThread extends Thread {
        // The MC boot's log4j init replaces System.out and swallows our
        // milestones; the result file is the reliable channel.
        static java.io.FileOutputStream result;
        static void say(String s) {
            try {
                if (result == null) result = new java.io.FileOutputStream("ping-result.txt");
                result.write((s + "\n").getBytes("UTF-8"));
                result.flush();
            } catch (Exception e) {}
            System.out.println(s);
        }
        static int attempts = 0;
        static Socket sock;
        static InputStream in;
        static ByteArrayOutputStream acc = new ByteArrayOutputStream();
        static boolean finished = false;

        public PingThread(String name) { super(name); }

        public void run() {
            if (finished) return;
            say("[ping-enter] n=" + attempts);
            try {
                // NO park here: the park's drain nests a serve chain that can
                // wedge inside a netty loop's infinite run(), deadlocking this
                // body inside its own park. thread_start already marks the rec
                // schedulable, so the serve passes reach us without parking.
                if (attempts < 8 || attempts % 25 == 0) {
                    say("[ping-pass] n=" + attempts + " sock=" + (sock != null));
                }
                if (sock == null) {
                    attempts++;
                    if (attempts > 6000) {
                        say("PING FAIL after " + attempts + " attempts");
                        finished = true;
                        return;
                    }
                    sock = new Socket("127.0.0.1", 25565);
                    sock.setSoTimeout(5000);
                    in = sock.getInputStream();
                    OutputStream out = sock.getOutputStream();
                    ByteArrayOutputStream f1 = new ByteArrayOutputStream();
                    ByteArrayOutputStream hb = new ByteArrayOutputStream();
                    writeVarint(hb, 0x00);           // handshake id
                    writeVarint(hb, PROTO);
                    byte[] addr = "127.0.0.1".getBytes(StandardCharsets.US_ASCII);
                    writeVarint(hb, addr.length); hb.write(addr);
                    hb.write(0x63); hb.write(0xdd);  // 25565 big-endian
                    writeVarint(hb, 1);              // next-state = status
                    byte[] pkt = hb.toByteArray();
                    writeVarint(f1, pkt.length); f1.write(pkt);
                    writeVarint(f1, 1); f1.write(0x00); // status request
                    byte[] head = f1.toByteArray();
                    out.write(head, 0, head.length);
                    return; // end the pass; read on the next ones
                }
                // read step: pull whatever arrived; try to parse the frame
                int n = in.read();
                if (n < 0) throw new EOFException("eof");
                acc.write(n);
                while (in.available() > 0) {
                    int b = in.read();
                    if (b < 0) break;
                    acc.write(b);
                }
                byte[] all = acc.toByteArray();
                // frame: varint len [id 0x00] varint strlen json...
                int p = 0;
                int flen = 0, shift = 0;
                while (p < all.length) {
                    int b = all[p++] & 0xFF;
                    flen |= (b & 0x7F) << shift;
                    if ((b & 0x80) == 0) break;
                    shift += 7;
                }
                if (p + flen > all.length) return; // frame incomplete; keep reading next pass
                int q = p;
                int id = all[q++] & 0xFF;
                if (id != 0x00) throw new IOException("unexpected packet id " + id);
                int slen = 0; shift = 0;
                while (q < p + flen) {
                    int b = all[q++] & 0xFF;
                    slen |= (b & 0x7F) << shift;
                    if ((b & 0x80) == 0) break;
                    shift += 7;
                }
                if (q + slen > p + flen) return; // json incomplete
                String status = new String(all, q, slen, StandardCharsets.UTF_8);
                say("STATUS len=" + slen);
                say(status.length() > 400 ? status.substring(0, 400) + "..." : status);
                // ping/pong
                OutputStream out = sock.getOutputStream();
                ByteArrayOutputStream f2 = new ByteArrayOutputStream();
                writeVarint(f2, 9); f2.write(0x01);
                long payload = 0x1122334455667788L;
                for (int i = 7; i >= 0; i--) f2.write((int)(payload >>> (8 * i)) & 0xFF);
                byte[] pingb = f2.toByteArray();
                out.write(pingb, 0, pingb.length);
                // the pong: read it in later passes
                acc.reset();
                ByteArrayOutputStream pongAcc = acc;
                while (!finished) {
                    int b = in.read();
                    if (b < 0) throw new EOFException("eof before pong");
                    pongAcc.write(b);
                    byte[] pa = pongAcc.toByteArray();
                    if (pa.length >= 10 && (pa[0] & 0x80) == 0 && (pa[0] & 0x7F) == 9
                        && (pa[1] & 0xFF) == 0x01) {
                        long pong = 0;
                        for (int i = 0; i < 8; i++) pong = (pong << 8) | (pa[2 + i] & 0xFF);
                        say("PONG id=1 payload=" + Long.toHexString(pong)
                            + (pong == 0x1122334455667788L ? " MATCH" : " MISMATCH"));
                        say("PING DONE");
                        finished = true;
                    }
                }
            } catch (IOException e) {
                // The sandbox's optimistic connect succeeds instantly but the
                // first read can fail with ENOTCONN while the TCP handshake is
                // still completing. b254f: KEEP the socket and retry the read
                // on the NEXT pass. The old code closed and reconnected every
                // attempt — 1820 rapid connects left 2504 half-open entries in
                // the kernel accept queue and every accept4 probe came back
                // EAGAIN (r94 evidence: 513 probes fd=8013 epoll_n=0
                // accept_err=11 while ss showed Recv-Q 2504). Only a real
                // EOF/closed peer justifies dropping the socket.
                String msg = e.getMessage() == null ? "" : e.getMessage();
                if (e instanceof EOFException || msg.contains("ECONNRESET")
                    || msg.contains("EPIPE") || msg.contains("Socket closed")) {
                    say("[ping-ioerr] n=" + attempts + " " + e + " (reconnecting)");
                    try { if (sock != null) sock.close(); } catch (IOException ignore) {}
                    sock = null;
                    in = null;
                    acc.reset();
                } else {
                    // ENOTCONN or similar: the handshake still in flight.
                    // Do not close; just end this pass and retry the read.
                    if (attempts < 8 || attempts % 100 == 0) {
                        say("[ping-wait] n=" + attempts + " " + e);
                    }
                }
            } catch (Exception e) {
                say("ping-loop error: " + e);
                e.printStackTrace(System.out);
                System.out.flush();
                finished = true;
            }
        }
    }
}
