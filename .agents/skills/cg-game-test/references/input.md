# P2 画面与输入

## 先核对窗口

用 client_list 重新确认完整 instance_id。三个 P2 工具都要求显式传入该 ID。P9 使用 v4 管道，旧客户端不会被新版 MCP 发现。工具缺失时检查两端是否都已重新编译、重启。

调用 client_status 和 client_screenshot，核对场景、帧更新和操作目标。截图来自游戏帧缓冲，包含叠加层，可能包含私人信息。避免采集凭据，不把密码、验证码或剪贴板内容放入操作序列。授权登录使用 [登录自动化](login.md) 的专用接口。

以窗口左上角为原点，向右、向下为正。截图被缩放或 DPI 不同时，按所见图片的宽高分别换算到 status.width 和 status.height，向下取整。窗口尺寸变化后重取截图。不要使用桌面坐标。

## 输入工具

调用 input_sequence，参数示例如下。坐标仅示意，先从当前画面确定安全目标。

```json
{
  "instance_id": "<完整 ID>",
  "steps": [
    {"action":"move","x":320,"y":240},
    {"action":"wait","duration_ms":200},
    {"action":"click","x":320,"y":240,"button":"left"}
  ]
}
```

| action | 参数与行为 |
|---|---|
| move | x、y。移到控件后单独截图可检查悬停 |
| click | x、y、button，可选 hold_ms。双击用两次相同点击，中间可加短 wait |
| drag | x、y、to_x、to_y、button、duration_ms。先按下，逐帧移动，终点释放 |
| scroll | x、y、delta。垂直滚轮，先用 1 或 -1 观察方向 |
| keys | keys 为同时按下的键名数组，可选 hold_ms。依次按键分成多个步骤 |
| text | text 为可打印字符串，单步最多 256 个字符，支持中文。先核实输入框焦点，不自动提交 |
| wait | duration_ms 为等待毫秒数。场景切换后重新观察 |

按钮使用 left、middle、right。按键支持 A 到 Z、Key0 到 Key9、F1 到 F12、方向键、Enter、Space、Tab、Backspace、Delete、Home、End 等。组合键示例为 ["LeftControl","A"]。Escape 可能触发退出，客户端会拦截会直接退出的模拟 Escape。

每次请求 1 至 32 步，累计时长最多 8000 毫秒，按帧执行。单窗口一次一个输入序列。不要跨未确认的弹窗、交易、付费或丢弃确认连续点击。completed 只说明输入步骤执行完毕，用新截图和场景状态核实结果。

## 中断和验收

- 调用 client_stop_control 并传入 instance_id，可中断序列并恢复真实指针。窗口收到真实移动、按键、滚轮或文本时会打断模拟操作。中断不会撤回已执行的动作。超时先观察，避免重复提交。
- 双开时给 A、B 分别截图。只对 A 执行悬停、点击，确认 B 没有对应变化。核对截图上下方向、文字、比例与实际窗口一致。
- 在可恢复的界面验证滚轮、拖动窗口标题栏、长按、组合键和中文输入。输入测试不发送聊天。长按期间人工接管，核对后续步骤停止、指针恢复、未残留按下状态。
- 结束时对用过的实例调用 client_stop_control。记录前后台、窗口尺寸与观察结果。最小化后若帧停止，不推断后台操作成功。
