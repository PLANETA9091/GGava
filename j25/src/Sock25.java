import java.net.*;
import java.nio.channels.*;

public class Sock25 {
    public static void main(String[] args) throws Exception {
        ServerSocketChannel ch = ServerSocketChannel.open();
        System.out.println("open ok class=" + ch.getClass().getName());
        ch.bind(new InetSocketAddress("127.0.0.1", 0));
        System.out.println("bind ok bound=" + ch.socket().isBound());
        SocketAddress la = ch.getLocalAddress();
        System.out.println("local!=null " + (la != null));
        ch.configureBlocking(false);
        Selector sel = Selector.open();
        SelectionKey k = ch.register(sel, SelectionKey.OP_ACCEPT);
        System.out.println("register ok valid=" + k.isValid());
        ch.close();
        sel.close();
        System.out.println("done");
    }
}
