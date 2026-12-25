#!/opt/homebrew/Caskroom/miniconda/base/bin/python
"""
生成 8 套「计算机技术急救单 + To B 商业自动化」高转化闲鱼上架包：
1. 生成 8 张 1080x1080 商业级防查重高清主图 PNG
2. 自动入库到 xianyu_hub.db（绑定 account_id=1，不碰 real_sync 真实商品）
3. 写入配套「技术接单问诊」快捷话术与合规自动回复规则
4. 输出一键上架清单 Markdown 与 copy_next.sh 剪贴板提速脚本
"""

import json
import os
import sqlite3
from datetime import datetime
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

PROJECT_DIR = Path(__file__).resolve().parent.parent
DB_PATH = PROJECT_DIR / "data" / "xianyu_hub.db"
KIT_DIR = PROJECT_DIR / "publish_kit"
IMG_DIR = KIT_DIR / "images"
WEB_IMG_DIR = PROJECT_DIR / "web" / "publish_images"
IMG_DIR.mkdir(parents=True, exist_ok=True)
WEB_IMG_DIR.mkdir(parents=True, exist_ok=True)

FONT_BOLD = "/System/Library/Fonts/Hiragino Sans GB.ttc"
FONT_FALLBACK = "/System/Library/Fonts/STHeiti Medium.ttc"


def load_font(size: int, index: int = 1) -> ImageFont.FreeTypeFont:
    for path, idx in [(FONT_BOLD, index), (FONT_BOLD, 0), (FONT_FALLBACK, 0)]:
        if os.path.exists(path):
            try:
                return ImageFont.truetype(path, size, index=idx)
            except Exception:
                continue
    return ImageFont.load_default()


ITEMS = [
    {
        "idx": 1,
        "slug": "01_python_crawler",
        "category": "计算机技术急救单",
        "tag": "高周转主力 · 源头开发",
        "img_title_1": "Python 爬虫数据采集",
        "img_title_2": "定制开发 / 批量导出",
        "bullets": [
            "网页/接口/列表/评论 批量抓取转 Excel / CSV",
            "复杂动态渲染 & 加密参数分析 稳定定时跑",
            "交付完整源码 + 使用说明，支持远程调通",
        ],
        "badge_price": "¥19.9起 拍前询价",
        "palette": ("#0F172A", "#1E293B", "#38BDF8", "#FACC15", "#F8FAFC"),
        "title": "Python爬虫数据采集定制开发 网页批量抓取导出Excel CSV脚本代写",
        "price": 199.0,
        "min_price": 120.0,
        "stock": 99,
        "publish_price_tip": "建议闲鱼先挂 ¥19.9 或 ¥99 引流（按目标站难度阶梯报价 ¥150~¥800）",
        "description": (
            "【计算机科班一对一源头开发，非中介转包】\n"
            "专注 Python / Rust 高稳定性数据采集与自动化脚本定制：\n"
            "1. 支持公开网页、列表页、详情页、评论区、动态渲染页面及接口数据批量采集；\n"
            "2. 自动清洗去重，一键导出 Excel / CSV / JSON / SQLite 数据库；\n"
            "3. 支持定时监控网页价格与信息变动，自动推送提醒；\n"
            "4. 交付物：完整可运行源码（或打包成 Windows .exe / Mac 双击程序）+ 操作说明，远程包跑通。\n\n"
            "【拍前请直接发我以下 3 点，秒报价】\n"
            "① 目标网站或数据来源\n"
            "② 需要提取哪些字段、大概多少条\n"
            "③ 希望的交付时间\n\n"
            "注：仅承接合法合规公开数据与企业自有业务数据整理，标价为定金/基础参考价，拍前私聊评估工作量后改价。"
        ),
        "delivery_content": (
            "感谢下单！已收到您的 Python 数据采集定制需求。请把目标站点链接、需要的字段清单和期望格式直接发在这里，"
            "我先帮您做技术可行性验证并在平台内发样例数据截图确认，确认无误后再交付完整脚本/打包程序。"
        ),
    },
    {
        "idx": 2,
        "slug": "02_office_automation",
        "category": "计算机技术急救单",
        "tag": "高频刚需 · 当天可交",
        "img_title_1": "办公自动化脚本定制",
        "img_title_2": "PDF / Word / Excel 批处理",
        "bullets": [
            "几百份 PDF/Word/表格 一键提取汇总入库",
            "发票/合同/财务报表 批量核对与格式转换",
            "打包双击即用小软件，不懂代码也能直接跑",
        ],
        "badge_price": "¥19.9起 按需报价",
        "palette": ("#064E3B", "#065F46", "#34D399", "#FDE047", "#F0FDF4"),
        "title": "Python办公自动化脚本定制 PDF Word Excel批量提取合并处理工具代写",
        "price": 149.0,
        "min_price": 88.0,
        "stock": 99,
        "publish_price_tip": "建议闲鱼挂 ¥19.9 或 ¥88 引流（普通批处理 ¥100~¥300，带界面打包 ¥250~¥500）",
        "description": (
            "【告别重复复制粘贴，把 3 天手工活压成 10 秒自动跑完】\n"
            "承接各类办公效率自动化小工具定制（Windows / Mac 均可）：\n"
            "1. 几百份 PDF / Word / 图片文字批量提取关键字段，自动汇总生成标准 Excel；\n"
            "2. 多表自动核对、查重、拆分、合并、批量生成合同/通知书/成绩单；\n"
            "3. 文件夹批量重命名、图片批量裁剪压缩加水印、邮件/文档批量归档；\n"
            "4. 可打包为独立双击运行的桌面软件（.exe / .app），零编程基础直接上手。\n\n"
            "【沟通流程】\n"
            "直接发我脱敏后的 1~2 份样例文件和最终想要的 Excel 模板，10 分钟内评估工期并给明确报价，交付前先发实测录屏验收！"
        ),
        "delivery_content": (
            "感谢拍下办公自动化定制服务！请发送脱敏后的输入文件样例和您期望的输出表格格式，"
            "确认字段规则后马上开始编写并录屏演示效果。"
        ),
    },
    {
        "idx": 3,
        "slug": "03_env_deploy_rescue",
        "category": "计算机技术急救单",
        "tag": "远程急救 · 15分钟起效",
        "img_title_1": "开源项目本地部署",
        "img_title_2": "Python / CUDA / Docker 排错",
        "bullets": [
            "GitHub AI开源项目 / ComfyUI / Dify 本地部署",
            "解决 Python 依赖冲突 / CUDA 显卡 / Docker 报错",
            "Linux / Mac / Win 远程协助，修不好不收费",
        ],
        "badge_price": "¥29.9起 远程搞定",
        "palette": ("#311042", "#4C1D95", "#C084FC", "#FACC15", "#FAF5FF"),
        "title": "GitHub开源项目本地部署配置 Python CUDA Docker环境报错远程调试修复",
        "price": 99.0,
        "min_price": 60.0,
        "stock": 99,
        "publish_price_tip": "建议闲鱼挂 ¥29.9 或 ¥50 引流（简单报错 ¥50~¥99，全套项目部署 ¥150~¥350）",
        "description": (
            "【专业计算机工程排错，远程一步到位解决环境报错】\n"
            "承接各类开源项目安装部署与环境急救：\n"
            "1. AI 开源项目本地化部署：ComfyUI、Dify、n8n、OpenWebUI、Ollama、本地大模型及语音/视觉项目；\n"
            "2. 开发环境疑难报错：Python Conda 冲突、PyTorch CUDA GPU 不识别、Node/Rust/Java 编译失败、Docker 容器部署；\n"
            "3. 云服务器部署上线：Nginx 反向代理、HTTPS 证书配置、前后端联调、定时任务守护进程。\n\n"
            "【拍前发我】\n"
            "直接发报错截图 + 项目仓库地址 + 电脑配置（系统/显卡），确认能解决再拍，搞不定全额退！"
        ),
        "delivery_content": (
            "已收到您的环境部署/排错订单！请先发送完整报错文字或截图、项目链接以及您的操作系统/显卡型号，"
            "我核对完方案后立即安排远程协助调试。"
        ),
    },
    {
        "idx": 4,
        "slug": "04_chrome_extension",
        "category": "计算机技术急救单",
        "tag": "轻量化神器 · 源码交付",
        "img_title_1": "Chrome 浏览器插件定制",
        "img_title_2": "网页采集 / 自动填表 / AI辅助",
        "bullets": [
            "网页信息一键提取导出表格，解放运营双手",
            "后台表单批量自动填充、定时刷新监控提醒",
            "网页接入大模型：划词翻译/一键总结/辅助回复",
        ],
        "badge_price": "¥49起 源码可二开",
        "palette": ("#1E3A8A", "#1D4ED8", "#60A5FA", "#FDE047", "#EFF6FF"),
        "title": "Chrome浏览器插件定制开发 网页数据一键提取自动填表AI助手扩展代写",
        "price": 299.0,
        "min_price": 180.0,
        "stock": 99,
        "publish_price_tip": "建议闲鱼挂 ¥49 或 ¥199 引流（轻量扩展 ¥200~¥450，带 AI/后台交互 ¥500~¥1200）",
        "description": (
            "【跨境电商 / 自媒体运营 / SaaS 团队高频提效插件定制】\n"
            "标准 Manifest V3 架构，兼容 Chrome / Edge 浏览器，加载即用：\n"
            "1. 网页数据一键采集：把当前浏览页面/列表/详情数据一键整理导出 CSV/Excel；\n"
            "2. 自动化表单操作：重复后台录入、批量勾选、批量上传与定时监控弹窗提醒；\n"
            "3. AI 增强侧边栏：一键总结当前网页、按模板生成回复文案、对接 DeepSeek/通义千问 API。\n\n"
            "交付完整插件安装包 + 全部可读源码 + 安装教程，拍前私聊发需求细节即可免费出技术方案与报价。"
        ),
        "delivery_content": (
            "感谢选择 Chrome 插件定制！请发我目标网页场景、需要按钮实现的具体动作以及期望导出或展示的字段，"
            "我先给您出交互草图和功能清单确认后再开发。"
        ),
    },
    {
        "idx": 5,
        "slug": "05_tob_ai_workflow",
        "category": "To B 企业提效方案",
        "tag": "To B 高客单 · 降本增效",
        "img_title_1": "企业 AI 工作流定制搭建",
        "img_title_2": "Coze / Dify / n8n / 飞书自动化",
        "bullets": [
            "打通飞书多维表格 + 大模型 API 自动处理业务",
            "自动内容生产、客户线索清洗、工单分类与质检",
            "按企业真实 SOP 定制，交付后团队直接日常运行",
        ],
        "badge_price": "¥99起 企业定制",
        "palette": ("#111827", "#1F2937", "#F59E0B", "#34D399", "#FFFBEB"),
        "title": "ToB企业AI工作流搭建定制 Coze Dify n8n飞书多维表格自动化流水线",
        "price": 599.0,
        "min_price": 380.0,
        "stock": 50,
        "publish_price_tip": "建议闲鱼挂 ¥99 或 ¥299 咨询价（单条工作流 ¥400~¥800，企业多节点全套 ¥1200~¥3500）",
        "description": (
            "【面向中小公司 / 电商团队 / 工作室：用 AI 工作流省下 1~2 名重复人力成本】\n"
            "专注落地真正能每天跑起来的商业自动化流程：\n"
            "1. 平台全覆盖：Coze（扣子）、Dify、n8n、Make、飞书多维表格 + 自定义 Python/Rust 节点；\n"
            "2. 典型落地场景：\n"
            "   - 飞书多维表格自动汇总销售/运营数据 + AI 自动生成日报周报推送；\n"
            "   - 电商/内容团队热点采集 -> AI 去套话改写 -> 审核入库流水线；\n"
            "   - 客户咨询自动分类、资料自动提取入表、异常工单自动告警；\n"
            "3. 交付标准：完整工作流配置/源码 + 私有 API Key 接入 + 操作视频培训 + 7 天免费调优。\n\n"
            "欢迎老板/业务负责人直接私聊发目前最耗时的人工流程，免费为您评估自动化改造方案与 ROI！"
        ),
        "delivery_content": (
            "感谢企业级 AI 工作流定制下单！请把贵司当前的人工操作步骤（输入来源 -> 处理规则 -> 最终输出到飞书/表格/群通知）发给我，"
            "我先画出节点流程图与您确认细节。"
        ),
    },
    {
        "idx": 6,
        "slug": "06_tob_im_bot",
        "category": "To B 企业提效方案",
        "tag": "To B 刚需 · 7x24小时值守",
        "img_title_1": "企业微信 / 飞书 / 钉钉",
        "img_title_2": "自动化机器人 & 监控告警定制",
        "bullets": [
            "定时抓取业务/竞品/库存数据，自动推群日报",
            "群内 @机器人 查数据、查订单、触发审批流",
            "极低内存 Rust/Python 稳定常驻，支持私有服务器",
        ],
        "badge_price": "¥99起 私有部署",
        "palette": ("#0C4A6E", "#075985", "#38BDF8", "#FACC15", "#F0F9FF"),
        "title": "企业微信飞书钉钉机器人定制开发 业务数据自动监控告警日报推送系统",
        "price": 499.0,
        "min_price": 300.0,
        "stock": 50,
        "publish_price_tip": "建议闲鱼挂 ¥99 引流（单向定时推群 ¥300~¥500，双向交互查库+AI问答 ¥600~¥1800）",
        "description": (
            "【把核心经营数据和异常预警实时推送到老板/运营手机】\n"
            "承接企业微信、飞书、钉钉、Telegram 定制机器人与内部监控系统开发：\n"
            "1. 自动日报/周报：定时从数据库、后台系统、表格或网页拉取指标，生成可视化统计卡片推到工作群；\n"
            "2. 实时异常告警：网站宕机、接口报错、竞品调价、库存告急、关键订单变动秒级推送告警；\n"
            "3. 群内智能交互：员工在群里 @机器人 一句话查库存、查客户、问制度文档（可接 DeepSeek/通义千问）；\n"
            "4. 采用轻量高稳架构（Rust / Python），内存极低，可直接部署在企业自有服务器或普通电脑。\n\n"
            "拍前请发群平台类型（飞书/企微/钉钉）与期望推送的数据源，10 分钟给出准确工期和报价。"
        ),
        "delivery_content": (
            "感谢定制企业机器人服务！请告知您使用的办公平台（飞书/企业微信/钉钉）、数据来源以及需要推送的触发条件，"
            "确认后即刻搭建测试群演示验收。"
        ),
    },
    {
        "idx": 7,
        "slug": "07_tob_desktop_tool",
        "category": "To B 企业提效方案",
        "tag": "高溢价 · 独立软件交付",
        "img_title_1": "电商 / 工作室专用工具",
        "img_title_2": "跨平台桌面端软件定制打包",
        "bullets": [
            "Rust / Python 定制高性能低内存桌面工具 (.exe/.app)",
            "批量数据看板、多账号效率工作台、批量图文生成",
            "一次买断私有部署，无按月抽佣，源码可控",
        ],
        "badge_price": "¥199起 买断交付",
        "palette": ("#7C2D12", "#9A3412", "#FB923C", "#FEF08A", "#FFF7ED"),
        "title": "电商自媒体工作室专用软件定制 Rust Python桌面端工具打包exe app开发",
        "price": 699.0,
        "min_price": 450.0,
        "stock": 30,
        "publish_price_tip": "建议闲鱼挂 ¥199 引流（轻量单功能桌面工具 ¥500~¥1000，完整多模块工作台 ¥1500~¥4000）",
        "description": (
            "【拒绝按月交高额 SaaS 订阅费，为你的团队定制专属买断制内部工具】\n"
            "专注为电商卖家、自媒体工作室、小型企业定制高效轻量桌面工具（支持 Windows / macOS）：\n"
            "1. 批量素材与内容工具：批量生成商品主图/详情页、图文排版、视频/音频批量处理；\n"
            "2. 业务聚合中控台：多数据源监控看板、批量导入导出、SQLite 本地数据持久化与财务报表导出；\n"
            "3. 原生高性能低内存：支持 Rust 原生单二进制（仅十几 MB 内存）或 Python 打包双击运行，发给员工电脑直接用；\n"
            "4. 一次交付完整源码与打包脚本，数据 100% 留在自己电脑，安全可控。\n\n"
            "私聊发我你想要解决的业务痛点或参考软件截图，免费拆解 MVP 方案与阶梯报价！"
        ),
        "delivery_content": (
            "感谢选择定制桌面端工具！请把核心功能清单、使用系统（Windows/Mac）及参考界面发给我，"
            "我会先出一份清晰的功能验收清单和交付排期与您确认。"
        ),
    },
    {
        "idx": 8,
        "slug": "08_tob_private_ai",
        "category": "To B 企业提效方案",
        "tag": "高客单旗舰 · 私有化安全",
        "img_title_1": "中小商家私有知识库",
        "img_title_2": "AI 智能客服系统本地部署",
        "bullets": [
            "导入产品手册/报价单/话术库，精准问答防胡说",
            "无缝接入 DeepSeek / 通义千问 / 本地 Ollama 模型",
            "数据不出本地电脑，支持 API 接入自有网站/工作台",
        ],
        "badge_price": "¥199起 私有化部署",
        "palette": ("#134E4A", "#115E59", "#2DD4BF", "#FDE047", "#F0FDFA"),
        "title": "中小商家AI私有知识库智能客服本地部署 DeepSeek通义千问RAG问答定制",
        "price": 899.0,
        "min_price": 580.0,
        "stock": 30,
        "publish_price_tip": "建议闲鱼挂 ¥199 咨询价（基础本地知识库部署 ¥600~¥1000，定制客服+API集成 ¥1500~¥3500）",
        "description": (
            "【把公司产品文档、报价表、售后制度变成 7x24 小时精准应答的专属 AI 员工】\n"
            "适合中小电商、教育机构、外贸公司、律所/财税/咨询团队：\n"
            "1. 私有知识库构建（RAG）：支持批量导入 PDF / Word / Excel / 网页资料，回答严格基于内部文档，大幅降低大模型胡编乱造；\n"
            "2. 模型自由切换：支持接入 DeepSeek、通义千问、OpenAI API（成本极低），或纯离线部署本地 Ollama 模型，核心资料绝不外泄；\n"
            "3. 业务对接能力：提供标准 HTTP API 与网页管理后台，可嵌入企业官网、飞书/企微群或内部客服工作台；\n"
            "4. 交付包含：环境安装部署 + 知识库切片调优 + 提示词精调 + 售后维护说明。\n\n"
            "拍前私聊发我您的行业和文档类型，先帮您做免费演示效果测试，满意再拍！"
        ),
        "delivery_content": (
            "感谢订购私有知识库与 AI 客服部署方案！请先告知您的部署机器环境（云服务器/Mac/Win）、文档格式及期望接入的渠道，"
            "我们马上安排首轮知识库切片演示。"
        ),
    },
]


def draw_rounded_rect(draw, xy, radius, fill, outline=None, width=1):
    draw.rounded_rectangle(xy, radius=radius, fill=fill, outline=outline, width=width)


def wrap_text(draw, text, font, max_width):
    lines = []
    current = ""
    for ch in text:
        test = current + ch
        bbox = draw.textbbox((0, 0), test, font=font)
        if bbox[2] - bbox[0] <= max_width:
            current = test
        else:
            if current:
                lines.append(current)
            current = ch
    if current:
        lines.append(current)
    return lines


def render_cover(item: dict) -> Path:
    W, H = 1080, 1080
    bg_dark, card_bg, accent, gold, text_light = item["palette"]
    img = Image.new("RGB", (W, H), bg_dark)
    draw = ImageDraw.Draw(img)

    # 顶部与右下角装饰几何块（现代 SaaS 极简质感）
    draw.ellipse((-120, -140, 440, 380), fill=card_bg)
    draw.ellipse((740, 720, 1220, 1200), fill=card_bg)
    draw.rectangle((0, 0, W, 18), fill=accent)

    # 顶部行业分类胶囊 + 右上角价格引流标
    f_tag = load_font(34, 1)
    f_badge = load_font(32, 1)
    draw_rounded_rect(draw, (64, 68, 430, 134), 33, fill=card_bg, outline=accent, width=3)
    draw.text((92, 84), item["category"], font=f_tag, fill=accent)

    draw_rounded_rect(draw, (670, 68, 1016, 134), 33, fill=gold)
    draw.text((702, 84), item["badge_price"], font=f_badge, fill="#111827")

    # 副标签
    f_subtag = load_font(30, 0)
    draw.text((68, 168), item["tag"], font=f_subtag, fill="#CBD5E1")

    # 主标题（超大高对比，闲鱼搜索小缩略图一眼看清）
    f_h1 = load_font(82, 1)
    f_h2 = load_font(64, 1)
    draw.text((64, 228), item["img_title_1"], font=f_h1, fill=text_light)
    draw.text((64, 336), item["img_title_2"], font=f_h2, fill=gold)

    # 分隔高亮线
    draw.rectangle((64, 434, 240, 444), fill=accent)

    # 中部 3 条卖点卡片
    f_bullet = load_font(36, 0)
    y = 486
    for b in item["bullets"]:
        draw_rounded_rect(draw, (64, y, W - 64, y + 114), 22, fill=card_bg, outline="#334155", width=2)
        draw_rounded_rect(draw, (92, y + 30, 146, y + 84), 14, fill=accent)
        # 矢量绘制清晰对勾，彻底杜绝字体缺字方块
        draw.line(
            [(104, y + 58), (116, y + 70), (135, y + 46)],
            fill="#0F172A",
            width=6,
            joint="curve",
        )
        lines = wrap_text(draw, b, f_bullet, W - 270)
        ty = y + (36 if len(lines) == 1 else 16)
        for ln in lines[:2]:
            draw.text((172, ty), ln, font=f_bullet, fill=text_light)
            ty += 44
        y += 136

    # 底部信任背书横条
    draw_rounded_rect(draw, (64, 922, W - 64, 1024), 24, fill="#020617", outline=accent, width=2)
    f_foot = load_font(32, 1)
    draw.text(
        (98, 956),
        "计算机科班一对一直连  |  可先看样例  |  包远程跑通",
        font=f_foot,
        fill=gold,
    )

    out_path = IMG_DIR / f"{item['slug']}.png"
    img.save(out_path, "PNG", optimize=True)
    img.save(WEB_IMG_DIR / f"{item['slug']}.png", "PNG", optimize=True)
    return out_path


def seed_database():
    now = datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    con = sqlite3.connect(DB_PATH)
    con.row_factory = sqlite3.Row

    # 确认 1 号店铺存在
    acc = con.execute("SELECT id, name FROM accounts WHERE id = 1").fetchone()
    if not acc:
        acc = con.execute("SELECT id, name FROM accounts ORDER BY id ASC LIMIT 1").fetchone()
    if not acc:
        raise RuntimeError("数据库中没有找到闲鱼账号，请先启动一次应用初始化账号。")
    account_id = acc["id"]

    # 1) 清理残留的 demo 演示商品（不动 real_sync 和 manual）
    cur = con.execute("DELETE FROM products WHERE account_id = ? AND source = 'demo'", (account_id,))
    removed_demo = cur.rowcount

    # 2) 幂等写入 8 个计算机 + To B 商品（按 title 去重更新）
    inserted_products = 0
    updated_products = 0
    for item in ITEMS:
        pic_web_url = f"/publish_images/{item['slug']}.png"
        existing = con.execute(
            "SELECT id FROM products WHERE account_id = ? AND title = ?",
            (account_id, item["title"]),
        ).fetchone()
        if existing:
            con.execute(
                """
                UPDATE products
                SET price = ?, min_price = ?, stock = ?, description = ?,
                    delivery_content = ?, status = 'active', auto_polish = 1,
                    xianyu_coin_discount = 0, pic_url = ?, source = 'manual'
                WHERE id = ?
                """,
                (
                    item["price"],
                    item["min_price"],
                    item["stock"],
                    item["description"],
                    item["delivery_content"],
                    pic_web_url,
                    existing["id"],
                ),
            )
            updated_products += 1
        else:
            con.execute(
                """
                INSERT INTO products (
                    account_id, title, price, min_price, stock, description,
                    delivery_content, status, created_at, polish_count,
                    last_polished_at, auto_polish, xianyu_coin_discount,
                    external_item_id, pic_url, source
                ) VALUES (?, ?, ?, ?, ?, ?, ?, 'active', ?, 0, NULL, 1, 0, NULL, ?, 'manual')
                """,
                (
                    account_id,
                    item["title"],
                    item["price"],
                    item["min_price"],
                    item["stock"],
                    item["description"],
                    item["delivery_content"],
                    now,
                    pic_web_url,
                ),
            )
            inserted_products += 1

    # 3) 写入 6 条「技术接单问诊」快捷话术（按 shortcut 去重）
    quick_replies = [
        (
            "技术接单问诊",
            "通用需求三问",
            "你好在的！我是计算机专业一对一直连开发，方便直接发我这 3 点帮你秒评估报价：① 具体目标/参考案例 ② 期望实现的核心功能或字段 ③ 预计截止时间~",
            "/wq",
            10,
        ),
        (
            "技术接单问诊",
            "爬虫/采集报价问诊",
            "可以做的！方便发一下目标网站链接、需要提取哪些字段、大概多少数据量吗？我先免费帮您测一下页面结构，确认能稳定采集再给您准确报价。",
            "/pc",
            20,
        ),
        (
            "技术接单问诊",
            "To B 企业工作流问诊",
            "没问题，企业自动化项目我们做过很多（飞书/Coze/Dify/n8n/私有部署都可以）。方便简述一下目前人工最耗时的步骤吗？我先免费帮您画一版落地流程和阶梯报价。",
            "/tb",
            30,
        ),
        (
            "技术接单问诊",
            "交付与售后保障",
            "放心，全部走平台交易保障！交付前先发完整实测录屏/样例数据给您验收，满意再确认收货，交付含完整代码或双击可用程序+使用说明，7天内免费协助调通。",
            "/bz",
            40,
        ),
        (
            "技术接单问诊",
            "工期与加急说明",
            "小型脚本和环境部署一般当天就能交付，复杂 To B 工作流或独立桌面软件通常 1~3 天完成；着急的话我可以优先排单加急处理。",
            "/gq",
            50,
        ),
        (
            "技术接单问诊",
            "议价守底线回复",
            "老板，咱这是一对一纯定制代码开发+包远程调通和售后，不是网上几块钱的失效模板。您看如果需求模块可以精简成核心版，我帮您把预算压到最合适，直接平台改价拍下即可~",
            "/yj",
            60,
        ),
    ]
    qr_added = 0
    for grp, title, content, shortcut, sort_order in quick_replies:
        ex = con.execute("SELECT id FROM quick_replies WHERE shortcut = ?", (shortcut,)).fetchone()
        if not ex:
            con.execute(
                """
                INSERT INTO quick_replies (group_name, title, content, shortcut, sort_order, use_count, created_at)
                VALUES (?, ?, ?, ?, ?, 0, ?)
                """,
                (grp, title, content, shortcut, sort_order, now),
            )
            qr_added += 1

    # 4) 写入 3 条合规自动回复关键词规则（绑定 account_id=1，避免干扰已有默认规则）
    rules = [
        (
            "keyword",
            "技术单报价问诊自动回复",
            "contains",
            json.dumps(["怎么收费", "多少钱", "报价", "预算", "怎么算"], ensure_ascii=False),
            "你好在的！具体费用按功能复杂度评估（小型脚本/排错几十到两百，To B 工作流或桌面工具几百起）。方便把您的具体需求、样例或截止时间发在这里，我看完 5 分钟内给您明确一口价，全部走平台交易有保障~",
            json.dumps([account_id]),
            12,
        ),
        (
            "keyword",
            "技术单工期自动回复",
            "contains",
            json.dumps(["多久能好", "几天", "来得及吗", "加急", "今天能"], ensure_ascii=False),
            "你好！常规 Python 脚本、办公批处理和环境排错当天就能搞定；企业 AI 工作流或定制软件一般 1~3 天交付。您把需求发我先评估下工作量，着急可以优先排单处理~",
            json.dumps([account_id]),
            14,
        ),
        (
            "keyword",
            "To B 长期合作与验收保障",
            "contains",
            json.dumps(["公司", "企业", "长期", "源码", "怎么验收"], ensure_ascii=False),
            "你好，非常欢迎企业/团队长期合作！所有项目均交付完整可读源码或独立双击安装包（支持私有化部署，数据留本地），交付前先发实测录屏和样例数据给您验收，满意再平台确认收货~",
            json.dumps([account_id]),
            16,
        ),
    ]
    rule_added = 0
    for rtype, name, mode, kws, reply, scope, prio in rules:
        ex = con.execute("SELECT id FROM auto_reply_rules WHERE name = ?", (name,)).fetchone()
        if not ex:
            con.execute(
                """
                INSERT INTO auto_reply_rules (
                    rule_type, name, match_mode, keywords_json, reply_content,
                    account_scope_json, active_hours, enabled, priority, created_at
                ) VALUES (?, ?, ?, ?, ?, ?, '', 1, ?, ?)
                """,
                (rtype, name, mode, kws, reply, scope, prio, now),
            )
            rule_added += 1

    con.commit()
    total_products = con.execute("SELECT COUNT(*) FROM products WHERE account_id = ?", (account_id,)).fetchone()[0]
    con.close()
    return {
        "account_id": account_id,
        "account_name": acc["name"],
        "removed_demo": removed_demo,
        "inserted_products": inserted_products,
        "updated_products": updated_products,
        "total_products": total_products,
        "qr_added": qr_added,
        "rule_added": rule_added,
    }


def write_publish_docs_and_helper():
    md_lines = [
        "# 闲鱼 1 号「计算机技术急救单 + To B 商业自动化」极速上架清单",
        "",
        "> 本目录内 8 套商品均已同步写入你的 Rust 闲鱼管理台数据库，配套高清 `1080x1080` 主图在 `publish_kit/images/`，配套接单问诊话术与合规自动回复规则已全部就绪。",
        "",
        "## 2 分钟极速上架到真实闲鱼主页操作步骤",
        "1. 启动你的管理台（双击 `启动闲鱼管理台.command`），在「店铺」里点 1 号卡片 **「打开内置小窗」**。",
        "2. 在内置小窗顶部或页面中进入闲鱼 PC 发布页：`https://www.goofish.com/publish`（或直接用手机闲鱼发，防风控更稳）。",
        "3. 在 Mac 终端逐条运行一键复制脚本（自动把第 N 个商品完整文案复制进剪贴板，并在访达高亮对应高清主图）：",
        "   ```bash",
        f'   cd "{PROJECT_DIR}"',
        "   ./publish_kit/copy_next.sh 1   # 依次执行 1 到 8",
        "   ```",
        "4. 在发布页 `Cmd+V` 粘贴文案、把高亮的主图拖进去、填建议引流价，点发布即可（建议每发布 2 条间隔 3~5 分钟，更利于自然搜索加权）。",
        "",
        "---",
        "",
    ]

    for item in ITEMS:
        img_file = IMG_DIR / f"{item['slug']}.png"
        full_post = f"{item['title']}\n\n{item['description']}"
        (KIT_DIR / f"post_{item['idx']:02d}.txt").write_text(full_post, encoding="utf-8")

        md_lines.extend([
            f"## {item['idx']}. [{item['category']}] {item['title']}",
            f"- **主图文件**：`{img_file}`",
            f"- **管理台标价 / 议价底线**：¥{item['price']:.0f} / 底价 ¥{item['min_price']:.0f}",
            f"- **上架定价建议**：{item['publish_price_tip']}",
            f"- **一键复制命令**：`./publish_kit/copy_next.sh {item['idx']}`",
            "",
            "```text",
            full_post,
            "```",
            "",
        ])

    (KIT_DIR / "上架清单_直接复制.md").write_text("\n".join(md_lines), encoding="utf-8")

    helper_sh = """#!/usr/bin/env bash
set -euo pipefail

IDX="${1:-1}"
if ! [[ "$IDX" =~ ^[1-8]$ ]]; then
  echo "用法: ./publish_kit/copy_next.sh <1-8>"
  exit 1
fi

KIT_DIR="$(cd "$(dirname "$0")" && pwd)"
PADDED=$(printf "%02d" "$IDX")
TXT_FILE="$KIT_DIR/post_${PADDED}.txt"
IMG_FILE=$(ls "$KIT_DIR/images/${PADDED}_"*.png | head -n 1)

pbcopy < "$TXT_FILE"
open -R "$IMG_FILE"

echo "=========================================="
echo "[已复制第 ${IDX}/8 套商品完整标题+详情文案到剪贴板]"
echo "对应高清主图已在访达选中: $IMG_FILE"
echo "下一步: 切到闲鱼发布页 Cmd+V 粘贴文案，拖入访达选中的图片即可发布！"
echo "=========================================="
"""
    sh_path = KIT_DIR / "copy_next.sh"
    sh_path.write_text(helper_sh, encoding="utf-8")
    os.chmod(sh_path, 0o755)


if __name__ == "__main__":
    images = [str(render_cover(it)) for it in ITEMS]
    db_res = seed_database()
    write_publish_docs_and_helper()
    print(json.dumps({"images_generated": len(images), "db_result": db_res}, ensure_ascii=False, indent=2))
