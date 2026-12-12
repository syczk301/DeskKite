package dev.deskkite.preview;

interface IFileInbox {
    boolean start(String id, String device, String token);
    boolean registered();
    String peer();
    byte[] take();
    boolean reply(int route, in byte[] packet);
    void stop();
}
