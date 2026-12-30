# 战斗操作与验收

常规操作使用 [本地执行](fast.md) 的高级工具。以下逐步点击适用于验收窗口、定位选项或复现单个输入故障。若本地计划已提交指令，先核对回合与结果，不能重新点击相同命令。

1. 用 player、inventory、skills、pets 记录准备状态。需要快速布置条件时加载 gm.md，优先使用专用测试角色。核对职业、武器、技能等级、MP 和宠物状态。
2. 正常遇敌或在允许的地图发 [battlein]。用 wait_for 查询 battle 的 /active 等于 true。等待 phase 为 input，且 action 为 player、second 或 pet。playing 有值、pending 大于零或 action 为空时先等待。
3. 战斗单位按 position 识别。按与 me 是否同一十位区分阵营，显示站位用 display_me。区分 turn 与 display_turn。展示中的血量不一定已经结算。
4. 对照 panel 的名称、enabled 和 center 点击。防御、换位、逃跑可能立即提交。技能先排查技能行、翻页、招式行和耗魔；宠物指令可能直接进入技能列表。menu.rows 中只操作可用项，翻页使用 next 和 previous。战斗物品用 menu.cells 配合背包槽。召唤看宠物菜单，收回使用可用的 recall。
5. 有 menu.pending 时检查 targets。先把鼠标移动到目标 feet 附近的可见身体区域，读取 target 核对，再点击同一点。选错时用 back 取消。无目标招式可能直接提交。不要根据名称推断可选阵营或全体范围。
6. 比较提交前后的 action、turn、播放事件、实际扣魔和所有单位血量及状态。分别记录提交、命中、反击、闪避、死亡、复活和逃跑。无扣魔且无伤害时检查是否仍在选目标、是否跳过行动及是否收到新战斗消息，避免立刻重复同一指令。
7. 召唤、交换、收回、死亡后再召唤分别记录 pet_slot、场上单位和 pets。回到地图后复查所有槽、技能同步、HP、MP。未重新登录就恢复与重登后才恢复要分开记录。

## 表现回归

用 capture_frames 传 instance_id、count 2～6、interval_ms 0～1000。采样间距另含传输和 PNG 编码耗时，不能按固定帧率解释。结合 battle.units 的 animation 数组（动画 ID、片段、帧索引）、feet、playing、elapsed 和 diagnostics 观察动作、位移、弹道、音效请求。效果请求不证明扬声器实际发声。需要原版参照才能判断一致性。
