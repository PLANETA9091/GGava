import java.net.*;
import java.nio.channels.*;

public class Sock2p26 {
    public static void main(String[] args) throws Exception {
        ServerSocketChannel ch = ServerSocketChannel.open();
        ch.bind(new InetSocketAddress("127.0.0.1", 0));
        ch.configureBlocking(false);
        Selector sel = Selector.open();
        SelectionKey k = ch.register(sel, 0);   // netty: register with interest 0
        System.out.println("reg0 valid=" + k.isValid());
        try (Socket c = new Socket("127.0.0.1",
                ((InetSocketAddress) ch.getLocalAddress()).getPort())) {
            c.getOutputStream().write(42);
        }
        k.interestOps(SelectionKey.OP_ACCEPT);  // netty: doBeginRead submit
        System.out.println("interest=" + k.interestOps());
        int n = sel.select(1000);
        System.out.println("selected=" + n);
        for (SelectionKey sk : sel.selectedKeys()) {
            System.out.println("acceptable=" + sk.isAcceptable());
            System.out.println("accepted null=" + (ch.accept() == null));
        }
        ch.close();
        sel.close();
        System.out.println("done");
    }
}
