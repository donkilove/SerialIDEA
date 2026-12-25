# ComTester

一个 Windows 优先、纯 Rust + GPUI 的串口调试桌面程序。

## 运行

需要 Rust stable (MSVC) 工具链，以及 Windows 图形驱动。

```powershell
cargo run
```

首次构建会下载并编译 GPUI 及串口依赖。

## 当前功能

- 自动发现串口，约每两秒刷新；可选择 5–8 数据位、1/2 停止位、None/Odd/Even 校验和波特率。
- 内置模拟回环，不接硬件也能试用；支持文本或 HEX 输入以及无结尾、CRLF、LF、CR。
- ASCII/HEX 查看、接收和发送字节计数、冻结视图、复制和清空记录。
- 日志最多保留 4096 条；UI 事件队列满时显示丢弃字节数。

## 验证

```powershell
cargo test
cargo build
```
