-- Keep even a one-character edit to a ready-made task.
UPDATE schedules
   SET prompt = '分段简述 Elen 上周一到周日的情况，正常使用标点
- 做完和仍拖着的事
- 总花费和主要去向
- 求职投递进展
最后给本周一两条建议'
 WHERE builtin = 'weekly' AND prompt = '回顾我上周（周一到周日）：做完了哪些事、还拖着没做完的、花了多少钱（主要花在哪）、找工作的投递有什么进展。分几块写，简洁；最后给这周一两条建议。';

UPDATE schedules
   SET prompt = '分段简述 Elen 上月，与前月对比，正常使用标点
- 收支和总资产变化
- 读完的书、看完的影视和通关的游戏
- 绘画量'
 WHERE builtin = 'monthly' AND prompt = '回顾我上个月：收支和总资产的变化、读完看完的书和影视、通关的游戏、画了多少。分几块写，简洁；和再上一个月比一比。';

UPDATE schedules
   SET prompt = '把年度总结写成给 Elen 的信，称呼「你」，陪你回看这一年'
 WHERE builtin = 'yearly' AND prompt = '写我这一年的年度总结：一封写给我的信，陪我回看这一年。';
