# 记账软件 API 接口文档

## 概述

本文档描述了记账软件的后端 API 接口规范，用于前后端对接。所有接口遵循 RESTful 设计原则。

## 基础信息

- **Base URL**: `/api/v1` (建议)
- **Content-Type**: `application/json`
- **Authorization**: Bearer Token (需要在请求头中携带 `Authorization: Bearer {token}`)

## 通用响应格式

```json
{
  "code": 200,
  "message": "success",
  "data": {}
}
```

### 状态码说明

- `200`: 请求成功
- `400`: 请求参数错误
- `401`: 未授权或token过期
- `403`: 禁止访问
- `404`: 资源不存在
- `500`: 服务器内部错误

## 数据类型定义

### User (用户)

```typescript
interface User {
  id: string
  username: string
  email: string
  avatar?: string
  createdAt: string
}
```

### Account (账户)

```typescript
interface Account {
  id: string
  name: string
  type: 'bank' | 'cash' | 'credit' | 'alipay' | 'wechat' | 'other'
  balance: number
  color: string
  description?: string
  createdAt: string
  updatedAt: string
}
```

### Category (分类)

```typescript
interface Category {
  id: string
  name: string
  type: 'expense' | 'income'
  icon: string
  color: string
  parentId?: string
  children?: Category[]
  createdAt: string
  updatedAt: string
}
```

### Bill (账单)

```typescript
interface Bill {
  id: string
  type: 'expense' | 'income' | 'transfer'
  amount: number
  categoryId?: string
  category?: Category
  accountId: string
  account?: Account
  targetAccountId?: string // 转账目标账户
  targetAccount?: Account
  description?: string
  date: string
  createdAt: string
  updatedAt: string
}
```

### 分页响应

```typescript
interface PaginatedResponse<T> {
  list: T[]
  total: number
  page: number
  pageSize: number
  totalPages: number
}
```

## 1. 认证模块 (Auth)

### 1.1 用户登录

**请求**
```http
POST /auth/login
```

**请求体**
```json
{
  "username": "string",
  "password": "string"
}
```

**响应**
```json
{
  "code": 200,
  "message": "success",
  "data": {
    "user": {
      "id": "string",
      "username": "string",
      "email": "string",
      "avatar": "string",
      "createdAt": "2023-01-01T00:00:00Z"
    },
    "token": "string"
  }
}
```

### 1.2 用户注册

**请求**
```http
POST /auth/register
```

**请求体**
```json
{
  "username": "string",
  "email": "string",
  "password": "string",
  "confirmPassword": "string"
}
```

**响应** (同登录响应格式)

### 1.3 获取当前用户信息

**请求**
```http
GET /auth/me
Authorization: Bearer {token}
```

**响应**
```json
{
  "code": 200,
  "message": "success",
  "data": {
    "id": "string",
    "username": "string",
    "email": "string",
    "avatar": "string",
    "createdAt": "2023-01-01T00:00:00Z"
  }
}
```

### 1.4 用户登出

**请求**
```http
POST /auth/logout
Authorization: Bearer {token}
```

**响应**
```json
{
  "code": 200,
  "message": "success",
  "data": null
}
```

### 1.5 刷新Token

**请求**
```http
POST /auth/refresh
Authorization: Bearer {token}
```

**响应**
```json
{
  "code": 200,
  "message": "success",
  "data": {
    "token": "string"
  }
}
```

### 1.6 验证Token

**请求**
```http
POST /auth/verify
Authorization: Bearer {token}
```

**响应**
```json
{
  "code": 200,
  "message": "success",
  "data": {
    "token": "string"
  }
}
```

### 1.7 修改密码

**请求**
```http
PUT /auth/password
Authorization: Bearer {token}
```

**请求体**
```json
{
  "oldPassword": "string",
  "newPassword": "string"
}
```

### 1.8 重置密码

**请求**
```http
POST /auth/reset-password
```

**请求体**
```json
{
  "email": "string"
}
```

## 2. 账户模块 (Account)

### 2.1 获取账户列表

**请求**
```http
GET /accounts
Authorization: Bearer {token}
```

**响应**
```json
{
  "code": 200,
  "message": "success",
  "data": [
    {
      "id": "string",
      "name": "招商银行",
      "type": "bank",
      "balance": 1000.00,
      "color": "#FF5722",
      "description": "工资卡",
      "createdAt": "2023-01-01T00:00:00Z",
      "updatedAt": "2023-01-01T00:00:00Z"
    }
  ]
}
```

### 2.2 获取账户详情

**请求**
```http
GET /accounts/{id}
Authorization: Bearer {token}
```

### 2.3 创建账户

**请求**
```http
POST /accounts
Authorization: Bearer {token}
```

**请求体**
```json
{
  "name": "招商银行",
  "type": "bank",
  "balance": 1000.00,
  "color": "#FF5722",
  "description": "工资卡"
}
```

### 2.4 更新账户

**请求**
```http
PUT /accounts/{id}
Authorization: Bearer {token}
```

### 2.5 删除账户

**请求**
```http
DELETE /accounts/{id}
Authorization: Bearer {token}
```

### 2.6 获取账户余额

**请求**
```http
GET /accounts/{id}/balance
Authorization: Bearer {token}
```

**响应**
```json
{
  "code": 200,
  "message": "success",
  "data": {
    "balance": 1000.00
  }
}
```

### 2.7 获取所有账户总资产

**请求**
```http
GET /accounts/assets
Authorization: Bearer {token}
```

**响应**
```json
{
  "code": 200,
  "message": "success",
  "data": {
    "total": 5000.00,
    "accounts": [账户列表]
  }
}
```

## 3. 分类模块 (Category)

### 3.1 获取分类列表

**请求**
```http
GET /categories?type={type}
Authorization: Bearer {token}
```

**查询参数**
- `type` (可选): `expense` | `income` - 分类类型

**响应**
```json
{
  "code": 200,
  "message": "success",
  "data": [
    {
      "id": "string",
      "name": "餐饮",
      "type": "expense",
      "icon": "food",
      "color": "#FF5722",
      "parentId": null,
      "children": [],
      "createdAt": "2023-01-01T00:00:00Z",
      "updatedAt": "2023-01-01T00:00:00Z"
    }
  ]
}
```

### 3.2 创建分类

**请求**
```http
POST /categories
Authorization: Bearer {token}
```

**请求体**
```json
{
  "name": "餐饮",
  "type": "expense",
  "icon": "food",
  "color": "#FF5722",
  "parentId": null
}
```

### 3.3 更新分类

**请求**
```http
PUT /categories/{id}
Authorization: Bearer {token}
```

### 3.4 删除分类

**请求**
```http
DELETE /categories/{id}
Authorization: Bearer {token}
```

### 3.5 获取分类统计

**请求**
```http
GET /categories/stats?startDate={startDate}&endDate={endDate}
Authorization: Bearer {token}
```

**响应**
```json
{
  "code": 200,
  "message": "success",
  "data": {
    "expense": [
      {
        "categoryId": "string",
        "categoryName": "餐饮",
        "amount": 500.00
      }
    ],
    "income": [
      {
        "categoryId": "string",
        "categoryName": "工资",
        "amount": 8000.00
      }
    ]
  }
}
```

## 4. 账单模块 (Bill)

### 4.1 获取账单列表

**请求**
```http
GET /bills?page={page}&pageSize={pageSize}&type={type}&categoryId={categoryId}&accountId={accountId}&startDate={startDate}&endDate={endDate}&keyword={keyword}
Authorization: Bearer {token}
```

**查询参数**
- `page` (必需): 页码，从 1 开始
- `pageSize` (必需): 每页数量
- `type` (可选): `expense` | `income` | `transfer` - 账单类型
- `categoryId` (可选): 分类ID
- `accountId` (可选): 账户ID
- `startDate` (可选): 开始日期 (YYYY-MM-DD)
- `endDate` (可选): 结束日期 (YYYY-MM-DD)
- `keyword` (可选): 搜索关键词

**响应**
```json
{
  "code": 200,
  "message": "success",
  "data": {
    "list": [
      {
        "id": "string",
        "type": "expense",
        "amount": 100.00,
        "categoryId": "string",
        "category": {
          "id": "string",
          "name": "餐饮",
          "type": "expense",
          "icon": "food",
          "color": "#FF5722"
        },
        "accountId": "string",
        "account": {
          "id": "string",
          "name": "招商银行",
          "type": "bank"
        },
        "targetAccountId": "string",
        "targetAccount": {
          "id": "string",
          "name": "支付宝",
          "type": "alipay"
        },
        "description": "午餐",
        "date": "2023-01-01",
        "createdAt": "2023-01-01T00:00:00Z",
        "updatedAt": "2023-01-01T00:00:00Z"
      }
    ],
    "total": 100,
    "page": 1,
    "pageSize": 20,
    "totalPages": 5
  }
}
```

### 4.2 获取账单详情

**请求**
```http
GET /bills/{id}
Authorization: Bearer {token}
```

### 4.3 创建账单

**请求**
```http
POST /bills
Authorization: Bearer {token}
```

**请求体**
```json
{
  "type": "expense",
  "amount": 100.00,
  "categoryId": "string",
  "accountId": "string",
  "targetAccountId": "string",
  "description": "午餐",
  "date": "2023-01-01"
}
```

### 4.4 更新账单

**请求**
```http
PUT /bills/{id}
Authorization: Bearer {token}
```

### 4.5 删除账单

**请求**
```http
DELETE /bills/{id}
Authorization: Bearer {token}
```

### 4.6 批量删除账单

**请求**
```http
DELETE /bills/batch
Authorization: Bearer {token}
```

**请求体**
```json
{
  "ids": ["string1", "string2", "string3"]
}
```

### 4.7 获取最近账单

**请求**
```http
GET /bills/recent?limit={limit}
Authorization: Bearer {token}
```

**查询参数**
- `limit` (可选): 限制数量，默认 10

### 4.8 搜索账单

**请求**
```http
GET /bills/search?keyword={keyword}&type={type}&categoryId={categoryId}&accountId={accountId}&startDate={startDate}&endDate={endDate}
Authorization: Bearer {token}
```

**查询参数**
- `keyword` (必需): 搜索关键词
- 其他参数同获取账单列表

**响应**
```json
{
  "code": 200,
  "message": "success",
  "data": {
    "bills": [账单列表],
    "stats": {
      "total": 10,
      "totalExpense": 500.00,
      "totalIncome": 1000.00
    }
  }
}
```

## 5. 统计模块 (Statistics)

### 5.1 获取统计数据

**请求**
```http
GET /statistics?startDate={startDate}&endDate={endDate}
Authorization: Bearer {token}
```

**查询参数**
- `startDate` (可选): 开始日期 (YYYY-MM-DD)
- `endDate` (可选): 结束日期 (YYYY-MM-DD)

**响应**
```json
{
  "code": 200,
  "message": "success",
  "data": {
    "totalExpense": 1000.00,
    "totalIncome": 2000.00,
    "balance": 1000.00,
    "categoryStats": [
      {
        "categoryId": "string",
        "categoryName": "餐饮",
        "amount": 500.00,
        "percentage": 50.0,
        "color": "#FF5722"
      }
    ],
    "monthlyStats": [
      {
        "month": "2023-01",
        "expense": 500.00,
        "income": 1000.00,
        "balance": 500.00
      }
    ],
    "recentTrend": [
      {
        "date": "2023-01-01",
        "expense": 100.00,
        "income": 200.00
      }
    ]
  }
}
```

### 5.2 获取月度统计

**请求**
```http
GET /statistics/monthly?year={year}
Authorization: Bearer {token}
```

**查询参数**
- `year` (可选): 年份，默认当前年份

### 5.3 获取趋势数据

**请求**
```http
GET /statistics/trend?days={days}
Authorization: Bearer {token}
```

**查询参数**
- `days` (可选): 天数，默认 7

**响应**
```json
{
  "code": 200,
  "message": "success",
  "data": [
    {
      "date": "2023-01-01",
      "expense": 100.00,
      "income": 200.00
    }
  ]
}
```

### 5.4 获取分类统计

**请求**
```http
GET /statistics/categories?type={type}&startDate={startDate}&endDate={endDate}
Authorization: Bearer {token}
```

**查询参数**
- `type` (必需): `expense` | `income` - 分类类型
- `startDate` (可选): 开始日期 (YYYY-MM-DD)
- `endDate` (可选): 结束日期 (YYYY-MM-DD)

### 5.5 获取本月统计

**请求**
```http
GET /statistics/current-month
Authorization: Bearer {token}
```

**响应**
```json
{
  "code": 200,
  "message": "success",
  "data": {
    "expense": 1000.00,
    "income": 2000.00,
    "balance": 1000.00,
    "expenseChange": 10.5,
    "incomeChange": -5.2
  }
}
```

### 5.6 获取年度统计

**请求**
```http
GET /statistics/yearly?year={year}
Authorization: Bearer {token}
```

**查询参数**
- `year` (可选): 年份，默认当前年份

**响应**
```json
{
  "code": 200,
  "message": "success",
  "data": {
    "totalExpense": 12000.00,
    "totalIncome": 24000.00,
    "balance": 12000.00,
    "monthlyData": [月度数据数组],
    "topCategories": [分类统计数组]
  }
}
```

## 错误处理

### 错误响应格式

```json
{
  "code": 400,
  "message": "请求参数错误",
  "data": null
}
```

### 常见错误码

- `400`: 请求参数错误
- `401`: 未授权，token无效或已过期
- `403`: 禁止访问，权限不足
- `404`: 资源不存在
- `409`: 资源冲突，如用户名已存在
- `422`: 数据验证失败
- `500`: 服务器内部错误

## 注意事项

1. **认证**: 除了登录、注册、重置密码接口外，其他所有接口都需要在请求头中携带有效的 Bearer Token
2. **日期格式**: 所有日期参数使用 ISO 8601 格式 (YYYY-MM-DD)
3. **金额精度**: 金额字段保留两位小数
4. **分页**: 页码从 1 开始，默认每页 20 条数据
5. **数据校验**: 服务端需要对所有输入数据进行校验
6. **软删除**: 建议对用户数据使用软删除策略
7. **权限控制**: 用户只能操作自己的数据
8. **账单类型说明**:
   - `expense`: 支出，需要 categoryId 和 accountId
   - `income`: 收入，需要 categoryId 和 accountId
   - `transfer`: 转账，需要 accountId 和 targetAccountId，不需要 categoryId
9. **账户类型说明**:
   - `bank`: 银行卡
   - `cash`: 现金
   - `credit`: 信用卡
   - `alipay`: 支付宝
   - `wechat`: 微信
   - `other`: 其他
10. **颜色格式**: 使用十六进制颜色码，如 #FF5722