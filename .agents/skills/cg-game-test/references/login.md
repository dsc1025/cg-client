# P9 登录自动化

用 client_list 确认当前进程的完整 instance_id，已知有效实例时直接调用。多开时按用户指定的实例操作。不要截图查密码，不用键鼠序列输入凭据。只操作用户授权的账号和服务器。

## 按场景选择工具

- Title、Servers、Login 用 login_game。传 instance_id、account 和目标角色。从标题或选服开始且配置多个服务器时，server 填从 1 开始的配置序号，不猜服务器。已经在登录表单时，省略 server 使用当前服务器，指定时会核对地址。
- 优先省略 password，客户端按服务器和账号读取 Windows 已保存密码。仅在用户授权并提供密码时传 password，明文参数可能出现在调用历史中。自动登录不更新本地账号记录和已保存密码。不要将凭据写入文件、截图、回复或测试报告。
- Roles 已到选角界面时用 select_role。角色列表刷新、正在进入、建角、删角期间不操作。缺少角色时停止，不代为创建。
- Map 上重登当前角色用 relogin，只传 instance_id。它会保存角色、退回选角并按原角色 ID 再次进入，沿用当前账号连接。测试断线重连或重新认证时不能用它代替。
- Map 上切换同账号角色用 switch_role。先验证目标存在且与当前角色不同。保存后按目标 ID 匹配刷新后的角色列表。重登和换角均需静止、关闭面板和对话、离开交易与战斗，可能影响组队状态。
- login_game、select_role、switch_role 必须在 role 和 name 中选择一项。role 从 1 开始，对应实际角色槽，空槽不顺延。name 是完整角色名，重名改用槽位。

例如已获授权使用已保存密码，从第一台配置服务器进入一号位时，调用 login_game 并替换占位值。

```json
{"instance_id":"<完整 ID>","account":"<授权账号>","server":1,"role":1}
```

## 验收与中断

一次调用最多等待 45 秒。确认 data.completed 为 true、data.scene 为 Map，核对 character、role、map、group、floor、x、y。enter_request_ms 表示从任务开始到提交选角的耗时，elapsed_ms 包含后续地图加载。rpc_ms 还包括管道访问。成功后无需额外截图或逐帧查询。

人工输入、client_stop_control、连接断开或超时会停止后续步骤，已提交的认证、保存和入场请求仍可能完成。先用 client_status 核对场景，回到地图后用 game_state 检查角色。认证失败不可循环重试，保存未确认时不得盲目再次登出。
