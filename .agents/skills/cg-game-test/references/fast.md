# P8 本地战斗执行

只在已授权的测试角色上操作。用 client_list 核对完整 instance_id，必要时用 game_state 的 player、battle 核对身份和当前行动者。已有任务或人工操作时避免争用。每条工具指令都传完整 instance_id，不依赖默认选择。

## 选择最少调用

- 单次普通攻击用 battle_attack，防御用 battle_guard，尝试逃跑用 battle_escape。指令以游戏实际可输入时机为准。
- 人物技能用 battle_skill，skill 填技能 ID，level 填技能快照中 techs[].level 的数值（1～10），不要从招式名称推断等级。若同级有多个招式，variant 必须与 skills 中 techs.name 完全相同。先确认技能已学、职业、武器与 MP 满足条件。
- 宠物行动用 battle_pet_attack，tech 为宠物招式 ID，默认 7300。没有对应招式会停止。不可把技能槽号当作招式 ID。
- target 填战斗位置 0～19。省略时选首个可用的存活敌人。治疗、复活等友方技能显式指定目标。自选和全体招式以游戏原有提交规则为准。固定目标死亡后不要盲目重发。
- 只测当前战斗用 auto_battle。rounds 为 1～20，从人物行动开始，人物普攻，第二次行动防御，宠物默认普攻。pet_tech 可指定本次宠物招式。需要自动换敌时省略 target。
- 测已学技能的多个等级用 test_skill，levels 按回合指定 1～20 个等级，每项 1～10，可重复。该工具不学习或升级技能。第二次行动防御，宠物按 pet_tech 或 7300 选敌。多等级招式名称不一致且同级有歧义时，分开调用 battle_skill。
- auto_battle 和 test_skill 的 timeout_ms 默认 40000，允许 500～45000。单次行动上限 8 秒。它们不会自行发 GM 命令或确认结算。

示例为测试气功弹，不发送截图。替换实例 ID，核实等级可用，再调用 test_skill。

```json
{"instance_id":"<ID>","skill":4,"levels":[1,2,3],"timeout_ms":40000}
```

## 连续遇敌

只有用户授权 GM 连战时才从静止的单人地图调用 battle_series。读取 gm.md 核对权限与地图条件。character 传角色原名，encounters 传 1～10，min_hp 传用户可接受的正整数血量下限。每次发 [battlein] 前检查角色名、地图、HP、组队和交易状态。采用普通攻击，每场最多 20 回合，正常结束时按 Enter 确认结算。总时限 45 秒。最低 HP 只在遇敌前检查，战斗中可能死亡。不会自动补血或重试。

检查 data.encounters 各条 reason 和 submitted。出现异常、人工接管、地图变化或超时时，先检查当前是否仍在战斗、是否已结算。client_stop_control 停止后续操作，不能撤销已提交动作。跨场数据需要按每场确认，不能用最后一场的结果代表全部。

## 性能与验收

- 单次行动的 submitted 表示已走完正常提交路径，不能作为命中或消耗证据。多回合读取 data.reason、completed、rounds_seen、submitted 和 samples。遇到提前结束、菜单被占用、目标遮挡、招式不可用等情况，按实际提交记录确认剩余项。禁止按原计划整批重发。
- samples 中 ms 为任务开始后的毫秒数。units 每项为 [位置,HP,MP,状态]。施法事件包含 caster、event_id、cost 和 hits，后者各项为 [目标,数值,标记]。数值含义依赖标记，须与前后状态交叉核对。一次回合有多个行动时不能将全部血量变化归给单次技能。
- rpc_ms 是 MCP 开始访问管道到收到回复的耗时，包含游戏等待，不包含 AI 决策。elapsed_ms 是客户端任务耗时，first_input_ms 是首次模拟点击前的等待，action_ms 是从该行动开始准备到提交的时间。各项存在包含关系，不能相加。若实测总时间远大于 rpc_ms，核对 AI 调用次数和调度间隔；若两者都高，核对帧率、回放、等待条件和服务端回执。
- 同地图、同职业装备、同目标条件下记录传统逐步操作与高级命令的工具调用数、耗时和实际结果。未做实测时不报告加速倍数。
