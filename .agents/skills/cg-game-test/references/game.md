# 游戏操作

先用 client_status 判断场景。Title 可用 Space 进入选服。Servers、Login、Roles 用截图辨认当前状态，登录凭据由用户处理。Roles 包含过渡阶段。没有明确授权不创建、删除角色或更改已保存凭据。Map 就绪后才读取在线数据。Offline 是离线浏览。

## 人物和地图

- player 提供名字、职业、等级、HP、MP、金币、剩余点和状态窗口开关。null 表示客户端尚未得到数据。
- map 提供 group、floor、width、height、player.x、player.y、ready、stationary 和 pending_npc。地图名可能暂为空。优先以组号和楼层辨别地图。
- walk_to 需要 instance_id、group、floor、目标格 x、y。只在当前地图且静止时发出。path_accepted 说明客户端已规划路线。等待 stationary 再核对坐标、场景和提示。途中遇敌时转入战斗流程。传送测试先记录入口和预期出口，再确认地图与坐标。无法到达时不要用 GM 直传冒充成功。
- 测试原生点击移动时，使用 player.screen 和 zoom。相对格偏移 dx、dy 对应屏幕偏移为 [(dx+dy)×32×zoom,(dy-dx)×24×zoom]。先核对是否有窗口挡住目标。
- entities 返回已加载的玩家、NPC、宠物、物品、金币。screen 是投影参考点。移动虚拟指针并核对 hovered 的对象 ID，再右键交互。传送石检查牌面、站位、pending_npc 和场景切换，同图传送也检查坐标。不要把相邻 NPC 或同名对象混为一人。

## 窗口和业务

地图中先检查 dialog，关闭输入焦点或对话后再用无修饰键 C 状态、K 技能、B 背包、P 宠物、V 装备。这些是开关，先读 open 再决定是否点击。F1 至 F3 可消耗快捷物品。

- dialog 给出 NPC 对话、当前页选项、按钮中心及商店 trade。读标题和对象，核对文字、价格、数量和余额后再点击。输入等待期间不要重复购买。切页后重新读坐标。
- inventory 的 slots 由 items 中的 slot 表示，0～7 为装备，8～27 为背包。cells 从 first_bag_slot 开始，含空格。用 slot 减去 first_bag_slot 定位，不能把压缩后的 items 数组下标当作物品槽。购买、使用、移动、拆分、穿脱前后按 ID 核对总数、槽位及金币。堆叠数量和商店购买数量分开验证。丢弃、出售只针对已批准物品。
- skills 的 synced、order、rows、skills 分别用于判断同步、排序、当前页和技能内容。按 slot 与 id 联合核实，检查 level、techs、cost、enabled。生产或鉴定先核对材料和空位，再通过界面操作并核对消耗和产物。
- pets 的 slot、state、skills_synced、skills、HP、MP 用于区分宠物。切换后比较所有槽，不能只检查窗口选中的一只。不要以技能为空直接判定丢失，先检查同步状态。放出与出战不同。
- social 提供 joined、party、trade 和 bank 缓存。对照两个实例的同一交易或组队过程。银行比较存取两侧数量和余额，不能把空缓存当作实际空仓。任务、图鉴、邮件等未提供结构化字段的窗口按截图和对话验证，保留无法观察的项目。
