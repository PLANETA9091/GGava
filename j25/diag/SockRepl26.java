import java.net.*;
import java.nio.channels.*;
import java.util.Set;

public class SockRepl26 {
    public static void main(String[] args) throws Exception {
        ServerSocketChannel ch = ServerSocketChannel.open();
        ch.bind(new InetSocketAddress("127.0.0.1", 0));
        ch.configureBlocking(false);
        Selector sel = Selector.open();
        ch.register(sel, SelectionKey.OP_ACCEPT);
        // netty's optimization: replace SelectorImpl.selectedKeys + publicSelectedKeys
        Class<?> impl = Class.forName("sun.nio.ch.SelectorImpl");
        Set<SelectionKey> repl = new java.util.HashSet<>();
        for (String fname : new String[] {"selectedKeys", "publicSelectedKeys"}) {
            java.lang.reflect.Field f = impl.getDeclaredField(fname);
            f.setAccessible(true);
            f.set(sel, repl);
        }
        System.out.println("replaced ok");
        int port = ((InetSocketAddress) ch.getLocalAddress()).getPort();
        try (Socket c = new Socket("127.0.0.1", port)) {
            c.getOutputStream().write(42);
        }
        int n = sel.select(1000);
        System.out.println("selected=" + n + " replSize=" + repl.size() + " jdkSize=" + sel.selectedKeys().size());
        for (SelectionKey sk : repl) {
            System.out.println("repl key fd-ready=" + sk.isAcceptable());
        }
        ch.close();
        sel.close();
        System.out.println("done");
    }
}
