import java.net.*;
import java.nio.charset.StandardCharsets;
import io.netty.bootstrap.ServerBootstrap;
import io.netty.channel.*;
import io.netty.channel.nio.NioEventLoopGroup;
import io.netty.channel.socket.nio.NioServerSocketChannel;

public class NettyAccept26 {
    public static void main(String[] args) throws Exception {
        EventLoopGroup group = new NioEventLoopGroup(1);
        try {
            ServerBootstrap b = new ServerBootstrap();
            b.group(group)
             .channel(NioServerSocketChannel.class)
             .childHandler(new ChannelInboundHandlerAdapter() {
                 @Override
                 public void channelActive(ChannelHandlerContext ctx) {
                     System.out.println("child-active " + ctx.channel().remoteAddress());
                 }
                 @Override
                 public void channelRead(ChannelHandlerContext ctx, Object msg) {
                     System.out.println("child-read " + msg.getClass().getName());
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
            // Cooperative yield: the event loop body runs inside this await
            // (obj_wait drain) — select fires, accept arms, childActive prints.
            group.next().submit(() -> null).await(500, java.util.concurrent.TimeUnit.MILLISECONDS);
            System.out.println("done");
        } finally {
            group.shutdownGracefully();
        }
    }
}
