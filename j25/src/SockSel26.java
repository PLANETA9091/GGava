import java.net.*;
import java.nio.channels.*;

public class SockSel26 {
    public static void main(String[] args) throws Exception {
        ServerSocketChannel ch = ServerSocketChannel.open();
        ch.bind(new InetSocketAddress("127.0.0.1", 0));
        ch.configureBlocking(false);
        Selector sel = Selector.open();
        SelectionKey k = ch.register(sel, SelectionKey.OP_ACCEPT);
        System.out.println("registered valid=" + k.isValid());
        int port = ((InetSocketAddress) ch.getLocalAddress()).getPort();
        try (Socket c = new Socket("127.0.0.1", port)) {
            c.getOutputStream().write(42);
        }
        int n = sel.select(1000);
        System.out.println("selected=" + n);
        int accepted = 0;
        for (SelectionKey sk : sel.selectedKeys()) {
            if (sk.isAcceptable()) {
                SocketChannel sc = ch.accept();
                System.out.println("accepted null=" + (sc == null));
                if (sc != null) accepted++;
            }
        }
        System.out.println("accepted=" + accepted);
        ch.close();
        sel.close();
        System.out.println("done");
    }
}
