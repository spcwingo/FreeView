// 
// This code is property of Celartem, Inc dba Extensis.
// Copyright (c) 1995-2023. All rights reserved.
// Use permitted only under license from Extensis.
// 
/* PUBLIC */

#include <stdio.h>

#define ASSERT(b) Assert(__FILE__, __LINE__, #b, (b))
void Assert(const char* file, int line, const char* str, int cond);

void checkCwd(void);

