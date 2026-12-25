package io.netty.channel.nio;

import java.net.*;
import java.nio.channels.*;

public class SockAtt26 {
    public static void main(String[] args) throws Exception {
        ServerSocketChannel ch = ServerSocketChannel.open();
        ch.bind(new InetSocketAddress("127.0.0.1", 0));
        ch.configureBlocking(false);
        Selector sel = Selector.open();
        String attach = "MY-ATTACHMENT";
        SelectionKey k = ch.register(sel, SelectionKey.OP_ACCEPT, attach);
        System.out.println("attach=" + k.attachment());
        SelectedSelectionKeySet set = new SelectedSelectionKeySet();
        Class<?> impl = Class.forName("sun.nio.ch.SelectorImpl");
        for (String fname : new String[] {"selectedKeys", "publicSelectedKeys"}) {
            java.lang.reflect.Field f = impl.getDeclaredField(fname);
            f.setAccessible(true);
            f.set(sel, set);
        }
        int port = ((InetSocketAddress) ch.getLocalAddress()).getPort();
        try (Socket c = new Socket("127.0.0.1", port)) {
            c.getOutputStream().write(42);
        }
        int n = sel.select(1000);
        int cnt = 0;
        for (SelectionKey sk : set) cnt++;
        System.out.println("selected=" + n + " nettySetCount=" + cnt);
        for (SelectionKey sk : set) {
            System.out.println("netty key acceptable=" + sk.isAcceptable()
                + " att=" + sk.attachment());
            SocketChannel sc = ch.accept();
            System.out.println("accepted null=" + (sc == null));
        }
        ch.close();
        sel.close();
        System.out.println("done");
    }
}
