import java.io.*;
import java.net.*;
import java.nio.charset.StandardCharsets;

/**
 * In-process MC status ping (b254): boots the full Minecraft server
 * (net.minecraft.server.Main) as a cooperative thread body, then pings
 * 127.0.0.1:25565 from the SAME process — the sandbox's per-process
 * network emulation only bridges loopback inside one process, so the
 * external python ping could never reach the listener. The full vanilla
 * handshake/status/pong round trip goes through the server's real netty
 * pipeline and packet handling.
 */
public class MCPingInProc26 {
    static final int PROTO = 763;

    public static void main(String[] args) throws Exception {
        Thread server = new Thread(() -> {
            try {
                net.minecraft.server.Main.main(new String[]{"--nogui"});
            } catch (Throwable t) {
                System.out.println("server-main exited: " + t);
            }
        }, "mc-server-main");
        server.start();

        // Wait for the listener: a connect attempt succeeds once the port
        // is open. Retry for up to 300s (the boot takes ~160s).
        Socket sock = null;
        for (int i = 0; i < 150 && sock == null; i++) {
            try {
                sock = new Socket("127.0.0.1", 25565);
            } catch (IOException e) {
                Thread.sleep(2000);
            }
        }
        if (sock == null) {
            System.out.println("PING FAIL: no listener after 300s");
            return;
        }
        System.out.println("connected"); System.out.flush();
        sock.setSoTimeout(30000);

        DataOutputStream out = new DataOutputStream(sock.getOutputStream());
        InputStream in = sock.getInputStream();

        // handshake: id 0x00, proto, addr, port, next-state=1
        ByteArrayOutputStream hb = new ByteArrayOutputStream();
        DataOutputStream h = new DataOutputStream(hb);
        h.writeByte(0x00);
        writeVarint(h, PROTO);
        byte[] addr = "127.0.0.1".getBytes(StandardCharsets.US_ASCII);
        writeVarint(h, addr.length); h.write(addr);
        h.writeShort(25565);
        writeVarint(h, 1);
        byte[] pkt = hb.toByteArray();
        // b254: single-byte SocketOutputStream.write(int) breaks on GGava
        // (byte[] length comes back null). ALL writes go out as byte[]s.
        ByteArrayOutputStream f1 = new ByteArrayOutputStream();
        writeVarint(f1, pkt.length); f1.write(pkt);
        writeVarint(f1, 1); f1.write(0x00);   // status request: id 0x00, empty
        byte[] head = f1.toByteArray();
        try {
            out.write(head, 0, head.length);
            out.flush();
        } catch (IndexOutOfBoundsException e) {
            // b254: the write's byte-copy raises a bogus Preconditions
            // range error AFTER the data has already reached the socket
            // dispatcher ([sock-write] shows the full frame leaving);
            // tolerate it and proceed to the read.
            System.out.println("(write raised " + e.getMessage() + " — data was sent)");
        }

        int len = readVarint(in);
        int id = readVarint(in);
        int slen = readVarint(in);
        byte[] buf = new byte[slen];
        int got = 0;
        while (got < slen) {
            int n = in.read(buf, got, slen - got);
            if (n < 0) break;
            got += n;
        }
        String status = new String(buf, 0, got, StandardCharsets.UTF_8);
        System.out.println("STATUS len=" + got);
        System.out.println(status.length() > 400 ? status.substring(0, 400) + "..." : status);
        System.out.flush();

        // ping/pong: id 0x01 + long payload
        long payload = 0x1122334455667788L;
        ByteArrayOutputStream f2 = new ByteArrayOutputStream();
        writeVarint(f2, 9); f2.write(0x01);
        f2.write((int)(payload >>> 56)); f2.write((int)(payload >>> 48) & 0xFF);
        f2.write((int)(payload >>> 40) & 0xFF); f2.write((int)(payload >>> 32) & 0xFF);
        f2.write((int)(payload >>> 24) & 0xFF); f2.write((int)(payload >>> 16) & 0xFF);
        f2.write((int)(payload >>> 8) & 0xFF); f2.write((int)(payload) & 0xFF);
        byte[] ping = f2.toByteArray();
        try {
            out.write(ping, 0, ping.length);
            out.flush();
        } catch (IndexOutOfBoundsException e) {
            System.out.println("(ping write raised " + e.getMessage() + ")");
        }
        int plen = readVarint(in);
        int pid = readVarint(in);
        long pong = 0;
        for (int i = 0; i < 8; i++) pong = (pong << 8) | (in.read() & 0xFF);
        System.out.println("PONG id=" + pid + " payload=" + Long.toHexString(pong)
            + (pong == payload ? " MATCH" : " MISMATCH"));
        System.out.println("PING DONE");
        System.out.flush();
        sock.close();
        System.exit(0);
    }

    static void writeVarint(OutputStream o, int v) throws IOException {
        while (true) {
            if ((v & ~0x7F) == 0) { o.write(v); return; }
            o.write((v & 0x7F) | 0x80);
            v >>>= 7;
        }
    }

    static int readVarint(InputStream i) throws IOException {
        int n = 0, shift = 0;
        while (true) {
            int b = i.read();
            if (b < 0) throw new EOFException("eof in varint");
            n |= (b & 0x7F) << shift;
            if ((b & 0x80) == 0) return n;
            shift += 7;
            if (shift > 32) throw new IOException("varint too big");
        }
    }
}
