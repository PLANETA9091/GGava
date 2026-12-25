import java.net.*;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicReference;
import io.netty.bootstrap.ServerBootstrap;
import io.netty.channel.*;
import io.netty.channel.nio.NioEventLoopGroup;
import io.netty.channel.socket.nio.NioServerSocketChannel;

public class NettyAccept26 {
    public static void main(String[] args) throws Exception {
        EventLoopGroup group = new NioEventLoopGroup(1);
        CountDownLatch readLatch = new CountDownLatch(1);
        AtomicReference<String> payload = new AtomicReference<>("(none)");
        try {
            ServerBootstrap b = new ServerBootstrap();
            b.group(group)
             .channel(NioServerSocketChannel.class)
             .childHandler(new ChannelInboundHandlerAdapter() {
                 @Override
                 public void channelActive(ChannelHandlerContext ctx) {
                     // remote port is an ephemeral OS choice — mask it so
                     // GGava and HotSpot output stay byte-comparable.
                     String ra = ctx.channel().remoteAddress().toString();
                     int c = ra.lastIndexOf(':');
                     System.out.println("child-active " + (c > 0 ? ra.substring(0, c) : ra) + ":<eph>");
                 }
                 @Override
                 public void channelRead(ChannelHandlerContext ctx, Object msg) {
                     // The buffer CLASS differs by allocator selection per VM;
                     // the PAYLOAD is what proves the read path. Verify it.
                     payload.set((msg instanceof io.netty.buffer.ByteBuf)
                         ? ((io.netty.buffer.ByteBuf) msg).toString(StandardCharsets.US_ASCII)
                         : msg.getClass().getName());
                     readLatch.countDown();
                 }
             });
            ChannelFuture f = b.bind(new InetSocketAddress("127.0.0.1", 0))
                               .syncUninterruptibly();
            System.out.println("bind ok=" + f.isSuccess());
            int port = ((InetSocketAddress) f.channel().localAddress()).getPort();
            try (Socket s = new Socket("127.0.0.1", port)) {
                s.getOutputStream().write("ping".getBytes(StandardCharsets.US_ASCII));
                s.getOutputStream().flush();
            }
            // Cooperative yield 1: accept + channelActive land here.
            group.next().submit(() -> null).await(500, java.util.concurrent.TimeUnit.MILLISECONDS);
            System.out.println("done");
            // The child read fires on the loop thread whenever it lands;
            // print from the MAIN thread after the marker so the order is
            // deterministic on both VMs (GGava's cooperative drain may run
            // the read inside the first await).
            readLatch.await(1, java.util.concurrent.TimeUnit.SECONDS);
            System.out.println("child-read " + payload.get());
        } finally {
            group.shutdownGracefully();
        }
    }
}
