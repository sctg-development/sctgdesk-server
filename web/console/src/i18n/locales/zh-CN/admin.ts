import type { Messages } from '@/i18n'

/** Messages of the administration views (users, groups, address books). */
export default {
  "admin": {
    "update": "更新",
    "fields": {
      "id": "ID",
      "alias": "别名",
      "hostname": "主机名",
      "login": "登录名",
      "platform": "平台",
      "username": "用户名",
      "password": "密码",
      "confirm": "确认",
      "email": "邮箱",
      "administrator": "管理员",
      "group": "分组",
      "guid": "GUID",
      "name": "名称",
      "note": "备注",
      "status": "状态",
      "admin": "管理员",
      "user": "用户",
      "rights": "权限"
    },
    "users": {
      "add": "添加用户",
      "edit": "编辑用户",
      "active": "启用",
      "inactive": "停用",
      "activate": "启用",
      "deactivate": "停用",
      "copied": "已复制！",
      "fillAll": "请填写所有字段",
      "mismatch": "密码与确认密码不一致",
      "addFailed": "添加用户失败",
      "updateFailed": "更新用户失败",
      "lastAdmin": "不能删除、停用或降级最后一个启用的管理员。请先将其他用户设为管理员。",
      "activateFailed": "启用用户 {name} 失败",
      "deactivateFailed": "停用用户 {name} 失败",
      "confirmDelete": "确定要删除此用户吗？",
      "deleted": "用户删除成功",
      "deleteFailed": "删除用户失败"
    },
    "groups": {
      "add": "添加分组",
      "update": "更新分组",
      "name": "分组名称",
      "confirmDelete": "确定要删除此分组吗？",
      "notEmpty": "此分组仍有用户：请先将他们移到其他分组再删除。",
      "deleteFailed": "删除分组失败。",
      "canConnectTo": "可连接",
      "canBeReachedBy": "可被以下分组连接"
    },
    "ab": {
      "personal": "个人地址簿",
      "createShared": "创建共享地址簿",
      "addShared": "添加共享地址簿",
      "sharedName": "共享地址簿名称",
      "update": "更新地址簿",
      "name": "地址簿名称",
      "viewRules": "查看规则",
      "addRule": "添加规则",
      "edit": "编辑地址簿",
      "delete": "删除地址簿",
      "confirmDelete": "确定要删除此地址簿吗？",
      "rulesTitle": "规则",
      "addRuleFor": "为 {ab} 添加规则",
      "nullOption": "空",
      "ruleError": "分组规则中的用户必须为空，用户规则中的分组必须为空",
      "rights": {
        "none": "无权限",
        "read": "只读",
        "write": "读写",
        "full": "完全控制"
      },
      "viewRights": {
        "none": "无",
        "read": "只读",
        "readWrite": "读写",
        "total": "完全控制",
        "unknown": "未知"
      }
    }
  }
} as Messages
