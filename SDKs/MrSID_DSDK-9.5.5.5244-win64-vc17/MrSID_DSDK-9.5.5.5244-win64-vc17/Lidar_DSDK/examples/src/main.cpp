// 
// This code is property of Celartem, Inc dba Extensis.
// Copyright (c) 1995-2023. All rights reserved.
// Use permitted only under license from Extensis.
// 
/* PUBLIC */

#include "main.h"
#include <stdlib.h>

int main(int argc, char *argv[])
{
   try
   {
      checkCwd();

      UserTutorial_iterator();
      UserTutorial_read();

      DumpMG4Info();
      IterateOverPoints();
      DecodeMG4ToTXT();
      DecodeMrSIDRaster();

      UserTest();

      printf("passed DSDK tests\n");
      return EXIT_SUCCESS;
   }
   catch(Error &e)
   {
      ::fprintf(stderr, "Error: %s:%d:%s: %s\n",
                e.filename(), e.line(), e.function(), e.what());
   }
   catch(std::exception &e)
   {
      ::fprintf(stderr, "std::exception: %s\n", e.what());
   }
   catch(...)
   {
      ::fprintf(stderr, "unknown exception\n");
   }
   return EXIT_FAILURE;
}
