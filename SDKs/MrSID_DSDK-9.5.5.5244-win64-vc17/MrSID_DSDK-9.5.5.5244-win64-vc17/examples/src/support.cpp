// 
// This code is property of Celartem, Inc dba Extensis.
// Copyright (c) 1995-2023. All rights reserved.
// Use permitted only under license from Extensis.
// 
/* PUBLIC */

#include "support.h"
#include <stdlib.h>

void
Assert(const char* file, int line, const char* str, int cond)
{
   if (cond) return;
   printf("*** assertion failed: %s  (%s:%d)\n",
          str, file, line);
   exit(1);
}

void
checkCwd()
{
   FILE* fp = fopen("README.txt","rb");
   if (!fp)
   {
      printf("*** example must be run from ./examples directory\n");
      exit(1);
   }
   fclose(fp);
}


