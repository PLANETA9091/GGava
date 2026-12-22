import java.net.*;
import io.netty.bootstrap.ServerBootstrap;
import io.netty.channel.*;
import io.netty.channel.nio.NioEventLoopGroup;
import io.netty.channel.socket.nio.NioServerSocketChannel;

public class Netty25 {
    public static void main(String[] args) throws Exception {
        EventLoopGroup group = new NioEventLoopGroup(1);
        try {
            ServerBootstrap b = new ServerBootstrap();
            b.group(group)
             .channel(NioServerSocketChannel.class)
             .childHandler(new ChannelInboundHandlerAdapter());
            ChannelFuture f = b.bind(new InetSocketAddress("127.0.0.1", 0))
                               .syncUninterruptibly();
            System.out.println("netty bind ok=" + f.isSuccess());
            if (!f.isSuccess() && f.cause() != null) {
                System.out.println("cause=" + f.cause());
            }
            Channel c = f.channel();
            System.out.println("local!=null " + (c.localAddress() != null));
            c.close().syncUninterruptibly();
            System.out.println("closed");
        } finally {
            group.shutdownGracefully();
        }
        System.out.println("done");
    }
}
